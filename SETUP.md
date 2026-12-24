
# Hardware configuration

Possible configurations:

- Raspberry Pi + USB Model : clean setup, one power supply.
- Raspberry Pi + RS232 Model : two power supplies, hands free phone and voice server setup possible (if 3.5mm jacks on modem)
- Microcontroller with Wifi (ESP32) + RS232 Model : low cost, hardware design and construction required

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

Define as an environment variable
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








