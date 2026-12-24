
# Hardware configuration

Possible configurations:

- Raspberry Pi + USB Model : clean setup, one power supply.
- Raspberry Pi + RS232 Model : two power supplies, hands free phone and voice server setup possible (if 3.5mm jacks on modem)
- Microcontroller with Wifi (ESP32) + modem chipset : low cost, hardware design and construction required

# Headless Raspberry Pi

Modern Raspberry have no `pi` user and SSH service configured by default.
New user and SSH must be configured in rpi-imager.

Alternatively, for headless setup, 
- SSH can be enabled by placing a file named `ssh`, without any extension, onto the boot partition of the SD card.
- User can be defined by placing a file named `userconf` or `userconf.txt` in the boot partition. This file should contain a single line of text, consisting of username:encrypted-password.
  So, your desired username, followed immediately by a colon, followed immediately by a representation of the password encrypted using `echo 'mypassword' | openssl passwd -6 -stdin`.

Finding the IP address of a headless Raspberry Pi:
- Connect to internet router web interface, typically `http://192.168.1.1/` with credentials on a sticker at the back of the router.
- or, map local netword with `nmap -sn 192.168.1.0/24`

# Serial port under Linux

Test modem with 
`minicom -D /dev/ttyACM0`

AT Commands

| Command | Description |
|---|---|
| ATD *number*; | Dial a number <br/>(";" = Remain in command mode after dialing) |
| ATH | Hook status (H/H0=Hangs-up, H1=Pick-up) |
| ATI | Modem brand, model & firmware information (ATI0 to ATI9 return different lines) |
| AT+VCID=1 | Caller ID selection on analog/V.92 voice modems. |
| ATZ | Reset modem. |


Define modem port as an environment variable
`export MQTT_SERIAL_PORT=/dev/tty.usbmodem246802461`

# MQTT provider

## AWS IoT Core

Find AWS endpoint
`~/.local/bin/aws iot describe-endpoint --endpoint-type iot:Data-ATS`

and declare environment variable
`export AWS_IOT_ENDPOINT=....-ats.iot.eu-west-3.amazonaws.com`

# Run and test

Run 
`./target/debug/hands-free-phone-iot --serial-port /dev/ttyACM0`

Test
`./target/debug/hands-free-phone-iot --console --mqtt-client-id hands-free-phone-iot-test --mqtt-sub-topic devices/incoming-call --mqtt-pub-topic devices/outgoing-call --device-cert-path certs/test.crt --device-key-path certs/test.key`

# Install as a service

## Prepare bash file to run 

`sudo vi /usr/local/bin/hands-free-phone-iot-service.sh`

```
#!/bin/bash
echo "hands free phone begin"
export AWS_IOT_ENDPOINT=......-ats.iot.eu-west-3.amazonaws.com
cd /home/kljh/galopin
/home/kljh/galopin/target/debug/hands-free-phone-iot --serial-port /dev/ttyACM0
echo "hands free phone end
```

`sudo chmod 755 /usr/local/bin/hands-free-phone-iot-service.sh`


## Create a systemd service

`sudo vi /etc/systemd/system/hands-free-phone-iot.service`

```
[Unit]
Description=Hands free phone service

[Service]
Type=exec
ExecStart=/usr/local/bin/hands-free-phone-iot-service.sh
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

`sudo systemd-analyze verify /etc/systemd/system/hands-free-phone-iot.service`

`sudo systemctl daemon-reload`

`sudo systemctl enable --now hands-free-phone-iot.service`

`systemctl is-enabled hands-free-phone-iot.service` 

## Check status / restart 

`systemctl status --no-pager hands-free-phone-iot.service` 

`sudo systemctl restart hands-free-phone-iot.service`
