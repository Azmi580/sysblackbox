# Özel D-Bus oturumunda çalışır: ajanı açar, veri yoluna çıkan ögeyi, menüsünü ve soketi yoklar, kapatır.
set -uo pipefail
sysblackbox-agent & p=$!
sleep 8
kill -0 $p 2>/dev/null || { wait $p; echo "ERKEN ÇIKTI: kod $?"; exit 1; }
sonuc=0
oge=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.ListNames | grep -oE 'org\.kde\.StatusNotifierItem-[0-9]+-[0-9]+' | head -1)
echo "öge: ${oge:-YOK}"
[[ -n $oge ]] || sonuc=1
if [[ -n $oge ]]; then
    gdbus call --session --dest "$oge" --object-path /StatusNotifierItem \
        --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierItem XAyatanaLabel || sonuc=1
    duzen=$(gdbus call --session --dest "$oge" --object-path /MenuBar --method com.canonical.dbusmenu.GetLayout 0 -- -1 '[]') || sonuc=1
    menu=$(grep -oE "'label': <'[^']+'>" <<<"$duzen" | sed -E "s/.*<'(.*)'>/\1/" | paste -sd'|')
    echo "menü: $menu"
    # Pencere kurulu değil: açma satırı yerine işlemci ve bellek değerleri durmalı.
    grep -qE 'Paneli aç|Open panel' <<<"$menu" && { echo "HATA: olmayan pencereyi açma satırı var"; sonuc=1; }
    [[ $menu == *[0-9]*Memory:*[0-9]* ]] || { echo "HATA: değer satırları yok"; sonuc=1; }
fi
python3 - <<'S' || sonuc=1
import glob, json, os, socket
yol = glob.glob(os.environ["XDG_RUNTIME_DIR"] + "/sysblackbox/*.sock")
s = socket.socket(socket.AF_UNIX); s.settimeout(5); s.connect(yol[0])
satir = s.makefile().readline()
print("soketten:", sorted(json.loads(satir))[:6])
S
kill $p; wait $p; kod=$?
echo "kapanma kodu: $kod"
[[ $kod == 0 && $sonuc == 0 ]]
