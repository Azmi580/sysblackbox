# Watt servisini elle deneme

Servis root yetkisiyle kurulur; gerçek güç sayacıyla henüz denenmedi. Depo kökünde:

```bash
sudo install -D -m755 target/watt/release/sysblackbox-watt /usr/libexec/sysblackbox-watt
sudo install -m644 crates/watt-servisi/kurulum/sysblackbox-watt.* /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl start sysblackbox-watt.socket
```

Saniyede bir tam sayı (watt) beklenir:

```bash
timeout 5 python3 -c 'import socket
s = socket.socket(socket.AF_UNIX); s.connect("/run/sysblackbox-watt.sock")
while d := s.recv(9): print(d)'
```

Sorun olursa `journalctl -u sysblackbox-watt -n 20`. Geri alma:

```bash
sudo systemctl stop sysblackbox-watt.socket sysblackbox-watt.service
sudo rm /etc/systemd/system/sysblackbox-watt.* /usr/libexec/sysblackbox-watt
sudo systemctl daemon-reload
```
