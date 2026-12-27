# test-package.sh'nin parçası: pencereyi Xvfb'de açar, her sayfayı dener.
# Pencere denemesinin araçları paketin bağımlılık denetiminden SONRA kurulur; eksiği örtmesinler.
apt-get install -y --no-install-recommends xvfb xauth dbus at-spi2-core x11-utils imagemagick procps >"$CIKTI/arac.log" 2>&1 ||
    kaydet "deneme araçları" KALDI arac.log
cat >/tmp/pencere.sh <<'S'
# pencere.sh AD SÜRE komut...: geçici D-Bus içinde açar, pencereyi arar, görüntü alır, kapatır.
ad=$1 sure=$2; shift 2
"$@" & p=$!
sleep "$sure"
if ! kill -0 $p 2>/dev/null; then wait $p; echo "ERKEN ÇIKTI: kod $?"; exit 1; fi
xwininfo -root -tree >"/tmp/calisma/$ad.pencereler"
import -window root "/tmp/calisma/$ad.png" 2>/dev/null
kill $p; wait $p
grep -qiE 'sysblackbox|sistem' "/tmp/calisma/$ad.pencereler" || { echo "PENCERE YOK"; cat "/tmp/calisma/$ad.pencereler"; exit 1; }
S
pencere() { # ad süre komut...
    yetkisiz env XDG_RUNTIME_DIR=/tmp/calisma \
        xvfb-run -a -s '-screen 0 1280x900x24' dbus-run-session -- bash /tmp/pencere.sh "$@"
}
hatalar() { grep -hE 'CRITICAL|WARNING|panicked|ERROR|error while' "$CIKTI/$1.log" |
    sed -E 's/^\([^)]*\): //; s/[0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]+: //' | sort | uniq -c; }
uyari_yaz() { # madde günlük
    local h; h=$(hatalar "$2")
    if [[ -z $h ]]; then kaydet "$1: GTK uyarısı" yok; else kaydet "$1: GTK uyarısı" VAR "$(head -4 <<<"$h" | tr -s ' \n' ' ')"; fi
}
adim "pencere --demo 12 sn açık kaldı" pencere-demo pencere pencere-demo 12 sysblackbox --demo
uyari_yaz "pencere --demo" pencere-demo
# Sayfa kimlikleri kaynaktan okunur; yeni sayfa eklenince burası değişmez.
sayfalar=$(mkdir /tmp/s && tar -xf /kaynak.tar -C /tmp/s --no-same-permissions ./crates/pencere/src/sayfalar && grep -rhA1 'fn kimlik' /tmp/s |
    grep -oE '"[a-z_-]+"' | tr -d '"' | sort -u)
[[ -n $sayfalar ]] || kaydet "sayfa listesi" KALDI "kaynakta bulunamadı"
for s in $sayfalar; do
    adim "sayfa $s" "sayfa-$s" pencere "sayfa-$s" 5 sysblackbox --demo --sayfa "$s"
    [[ -z $(hatalar "sayfa-$s") ]] || uyari_yaz "sayfa $s" "sayfa-$s"
done
adim "ajan + pencere (demosuz)" canli pencere canli 10 sh -c 'sysblackbox-agent & exec sysblackbox'
uyari_yaz "ajan + pencere" canli
pkill -u "$KULLANICI" sysblackbox 2>/dev/null
cp /tmp/calisma/*.png "$CIKTI/" 2>/dev/null
