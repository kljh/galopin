//! Bridge a serial port modem and MQTT:
//!   - each message received on SUB_TOPIC is written to the serial port (outgoing-call).
//!   - each status from the serial port is published to PUB_TOPIC (incoming-call)
//!
//! Configuration via command-line argument or environment variable (the argument wins):
//!   --aws-iot-endpoint    AWS_IOT_ENDPOINT    e.g. abc123xyz-ats.iot.eu-west-2.amazonaws.com  (required)
//!   --aws-iot-client-id   AWS_IOT_CLIENT_ID   MQTT client id (must be allowed by your IoT policy)
//!   --mqtt-sub-topic      MQTT_SUB_TOPIC      topic (wildcards OK) to subscribe to  [devices/outgoing-call]
//!   --mqtt-pub-topic      MQTT_PUB_TOPIC      topic to publish to                   [devices/incoming-call]
//!   --ca-path             CA_PATH             root certificate authority            [certs/rootCA.crt]
//!   --device-cert-path    CERT_PATH           device certificate                    [certs/device.crt]
//!   --device-key-path     KEY_PATH            device private key                    [certs/device.key]
//!   --serial-port         SERIAL_PORT         serial device, e.g. /dev/cu.usbserial-0001
//!   --serial-baud         SERIAL_BAUD         baud rate                             [115200]
//!
//! With `--console`, bridges stdin/stdout instead of the serial port (SERIAL_PORT not needed).

use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{bail, Context, Result};
use clap::Parser;
use rumqttc::{
    AsyncClient, Event, EventLoop, MqttOptions, Packet, QoS, TlsConfiguration, Transport,
};
use serde_json::{json, Value};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    sync::mpsc,
};
use tokio_serial::SerialPortBuilderExt;

#[derive(Parser)]
#[command(about = "Bridge a USB serial port modem with MQTT")]
struct Args {
    /// Use stdin/stdout instead of the serial port.
    #[arg(long)]
    console: bool,

    /// AWS IoT endpoint, from `aws iot describe-endpoint --endpoint-type iot:Data-ATS`.
    #[arg(long, env = "AWS_IOT_ENDPOINT")]
    aws_iot_endpoint: String,

    /// MQTT client id (must be allowed by your IoT policy).
    #[arg(long, env = "AWS_IOT_CLIENT_ID", default_value = "hands-free-phone-iot")]
    mqtt_client_id: String,

    /// Topic (wildcards OK) to subscribe to.
    #[arg(long, env = "MQTTSUB_TOPIC", default_value = "devices/outgoing-call")]
    mqtt_sub_topic: String,

    /// Topic to publish serial lines to.
    #[arg(long, env = "MQTT_PUB_TOPIC", default_value = "devices/incoming-call")]
    mqtt_pub_topic: String,

    /// Root certificate authority.
    #[arg(long, env = "CA_PATH", default_value = "certs/rootCA.crt")]
    ca_path: String,

    /// Device certificate.
    #[arg(long, env = "DEVICE_CERT_PATH", default_value = "certs/device.crt")]
    device_cert_path: String,

    /// Device private key.
    #[arg(long, env = "DEVICE_KEY_PATH", default_value = "certs/device.key")]
    device_key_path: String,

    /// Serial device, e.g. /dev/cu.usbserial-0001 (required unless --console).
    // e.g. /dev/tty.usbmodem246802461
    #[arg(long, env = "MQTT_SERIAL_PORT")]
    serial_port: Option<String>,

    /// Serial baud rate.
    #[arg(long, env = "MQTT_SERIAL_BAUD", default_value_t = 115200)]
    serial_baud: u32,
}

struct Config {
    endpoint: String,
    client_id: String,
    sub_topic: String,
    pub_topic: String,
    ca_path: String,
    cert_path: String,
    key_path: String,
    serial_port: Option<String>,
    serial_baud: u32,
}

impl Config {
    fn new(args: &Args) -> Self {
        Self {
            // /Users/kljh/.local/bin/aws
            endpoint: args.aws_iot_endpoint.clone(),
            client_id: args.mqtt_client_id.clone(),

            ca_path: args.ca_path.clone(),
            cert_path: args.device_cert_path.clone(),
            key_path: args.device_key_path.clone(),

            sub_topic: args.mqtt_sub_topic.clone(),
            pub_topic: args.mqtt_pub_topic.clone(),

            serial_port: args.serial_port.clone(),
            serial_baud: args.serial_baud,
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Build the outgoing message.
/// Replace this with whatever processing you need.
fn transform(source: &str, data: &[u8]) -> Vec<u8> {
    // Keep JSON as JSON; otherwise pass it through as a string.
    let body: Value = serde_json::from_slice(data)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(data).into_owned()));

    json!({
        "source": source,
        "body": body,
        "timestamp_ms": now_ms(),
    })
    .to_string()
    .into_bytes()
}

/// Extract what to write to the serial port from an incoming MQTT payload:
/// the `body` attribute if the payload is a JSON object that has one (a string
/// is written as-is, any other JSON value serialized), otherwise the raw payload.
fn serial_line(payload: &[u8]) -> Vec<u8> {
    match serde_json::from_slice::<Value>(payload) {
        Ok(Value::Object(mut obj)) => match obj.remove("body") {
            Some(Value::String(s)) => s.into_bytes(),
            Some(v) => v.to_string().into_bytes(),
            None => payload.to_vec(),
        },
        _ => payload.to_vec(),
    }
}

fn mqtt_client(cfg: &Config) -> Result<(AsyncClient, EventLoop)> {
    // --- TLS (mutual auth with the device certificate) ---
    let ca = fs::read(&cfg.ca_path).with_context(|| format!("reading {}", cfg.ca_path))?;
    let cert = fs::read(&cfg.cert_path).with_context(|| format!("reading {}", cfg.cert_path))?;
    let key = fs::read(&cfg.key_path).with_context(|| format!("reading {}", cfg.key_path))?;

    let mut opts = MqttOptions::new(&cfg.client_id, &cfg.endpoint, 8883);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_transport(Transport::Tls(TlsConfiguration::Simple {
        ca,
        alpn: None,
        client_auth: Some((cert, key)),
    }));

    Ok(AsyncClient::new(opts, 100))
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let cfg = Config::new(&args);

    // Subscribing to our own output would echo every serial line back to the port.
    if cfg.sub_topic == cfg.pub_topic {
        bail!("SUB_TOPIC and PUB_TOPIC must differ, or serial lines will be echoed back");
    }

    type Reader = Box<dyn AsyncRead + Unpin + Send>;
    type Writer = Box<dyn AsyncWrite + Unpin + Send>;
    let (serial_path, serial_in, mut serial_out): (String, Reader, Writer) = if args.console {
        println!("using console (stdin/stdout) instead of a serial port");
        ("console".into(), Box::new(tokio::io::stdin()), Box::new(tokio::io::stdout()))
    } else {
        let serial_path = cfg
            .serial_port
            .clone()
            .context("SERIAL_PORT or --serial-port must be set (or use --console)")?;
        let port = tokio_serial::new(&serial_path, cfg.serial_baud)
            .open_native_async()
            .with_context(|| format!("opening serial port {serial_path}"))?;
        let (serial_in, serial_out) = tokio::io::split(port);
        println!("opened {serial_path} at {} baud", cfg.serial_baud);
        (serial_path, Box::new(serial_in), Box::new(serial_out))
    };

    let (client, mut eventloop) = mqtt_client(&cfg)?;

    // MQTT -> serial. Writes happen in their own task so a slow port never
    // stalls the MQTT event loop.
    let (to_serial, mut to_serial_rx) = mpsc::channel::<Vec<u8>>(100);
    // AT modems only execute a command line once they receive CR (register S3);
    // with LF alone they just echo the characters back and keep waiting.
    let eol = if args.console { b'\n' } else { b'\r' };
    let writer = tokio::spawn(async move {
        while let Some(mut line) = to_serial_rx.recv().await {
            line.push(eol);
            serial_out.write_all(&line).await?;
            serial_out.flush().await?;
        }
        anyhow::Ok(())
    });

    // Serial -> MQTT. Publishing from a separate task (never from inside the
    // poll loop) avoids deadlocking on the client's request queue.
    let pub_client = client.clone();
    let pub_topic = cfg.pub_topic.clone();
    let source = serial_path.clone();
    let mut reader = tokio::spawn(async move {
        let mut serial_in = BufReader::new(serial_in);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            if serial_in.read_until(b'\n', &mut buf).await? == 0 {
                bail!("serial port closed");
            }
            let line = buf.trim_ascii_end();
            println!("read from serial port: {:?} ", line);
            if line.is_empty() {
                continue;
            }
            if let Ok(txt) = str::from_utf8(line) {
                println!("read from serial port: {:?} ", txt);
            }
            let out = transform(&source, line);
            match pub_client
                .publish(&pub_topic, QoS::AtLeastOnce, false, out)
                .await
            {
                Ok(()) => println!("serial -> {pub_topic}: {}", String::from_utf8_lossy(line)),
                Err(e) => eprintln!("publish failed: {e}"),
            }
        }
    });

    println!("connecting to {} as '{}'", cfg.endpoint, cfg.client_id);

    let outcome = loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                println!("shutting down");
                break Ok(());
            }
            res = &mut reader => {
                break match res {
                    Ok(Err(e)) => Err(e.context("reading serial port")),
                    Ok(Ok(())) => Ok(()),
                    Err(e) => Err(e.into()),
                };
            }
            event = eventloop.poll() => match event {
                // (Re)subscribe on every successful connect, since we use a clean session.
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    println!("connected; subscribing to {}", cfg.sub_topic);
                    if let Err(e) = client.try_subscribe(&cfg.sub_topic, QoS::AtLeastOnce) {
                        eprintln!("subscribe failed: {e}");
                    }
                }
                Ok(Event::Incoming(Packet::SubAck(ack))) => {
                    println!("subscription ack: {:?}", ack.return_codes);
                }
                Ok(Event::Incoming(Packet::Publish(p))) => {
                    let line = serial_line(&p.payload);
                    println!("{} -> serial: {}", p.topic, String::from_utf8_lossy(&line));
                    if to_serial.send(line).await.is_err() {
                        break Err(anyhow::anyhow!("serial writer stopped"));
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    // rumqttc reconnects on the next poll; back off a little first.
                    eprintln!("connection error: {e}; retrying in 5s");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    };

    let _ = client.disconnect().await;
    reader.abort();
    drop(to_serial);
    // A writer failure is the root cause of a "serial writer stopped" outcome.
    let result = match writer.await {
        Ok(Err(e)) => Err(e.context("writing serial port")),
        _ => outcome,
    };
    if args.console {
        // tokio's stdin read runs on a blocking thread that would keep the
        // runtime from shutting down until another line is typed; exit now.
        if let Err(e) = &result {
            eprintln!("Error: {e:?}");
        }
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }
    result
}
