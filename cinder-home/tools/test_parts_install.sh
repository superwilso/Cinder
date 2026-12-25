#!/usr/bin/env bash
# test_parts_install.sh — install_cinderhome.sh step 1g9 (the parts: deploy/parts.list) on the host.
#
# Same shape as test_wifi_install.sh: the lines between `# >>> parts` and `# <<< parts` run as they
# are, with /system and /contents pointed into a scratch root and $BB the host's tools. With
# CINDER_TEST_BUSYBOX="qemu-arm-static -L <rootfs> <rootfs>/xbin/busybox" (the player's firmware,
# extracted) they run in the player's own shell and tools instead.
set -u
HERE="$(cd "$(dirname "$0")/.." && pwd)"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
pass=0; fail=0
check() { if [ "$2" = "$3" ]; then echo "  ok   $1"; pass=$((pass+1));
  else echo "  FAIL $1 (got '$2', want '$3')"; fail=$((fail+1)); fi; }
INST="$HERE/deploy/install_cinderhome.sh"
BUSYBOX="${CINDER_TEST_BUSYBOX:-}"

R=
fresh() {
  R="$T/r$RANDOM$RANDOM"
  mkdir -p "$R/system/vendor/cinder" "$R/contents"
}
stage() {  # stage [suffix] — parts of one box, of either of two, and of a box ticked by default
  {
    echo '# a comment'
    printf '%s\n' 'de.words lang-de=0' 'zh-CN.words lang-zh-cn=0' 'Hans.otf lang-zh-cn=0 lang-ja=0'
    echo 'libcinder_shape.so font-arabic=0 font-hebrew=0 font-devanagari=0'
    echo 'Hebrew.ttf font-hebrew=0'
    echo "$THEME theme-fonts=1"
  } > "$R/contents/cinder-parts.list"
  for f in de.words zh-CN.words Hans.otf libcinder_shape.so Hebrew.ttf "$THEME"; do echo "$f body ${1:-}" > "$R/contents/cinder-part-$f"; done
}
THEME=Theme.ttf
conf() { printf '%s\n' CINDER_THEME_FONTS=0 "$@" > "$R/contents/cinder_components.conf"; }
saved() { printf '%s\n' "$@" > "$R/contents/cinder_components.conf"; }  # these lines and no others
HALF=   # a source name whose copy stops after three bytes
run() {
  { if [ -n "$BUSYBOX" ]; then echo "BB='bbox'"; echo "bbox() { $BUSYBOX \"\$@\"; }"; else echo 'BB='; fi
    echo "VENDOR=$R/system/vendor/cinder; COMPONENTS=$R/contents/cinder_components.conf"
    awk '/^comp_raw\(\) \{/ {f=1} /^comp_voltable\(\) \{/ {exit} f' "$INST"
    awk '/^btaac_put\(\) \{/ {f=1} f; f && /^\}/ {exit}' "$INST"
    awk '$0 ~ "^# <<< parts" {f=0} f; $0 ~ "^# >>> parts" {f=1}' "$INST" \
      | sed "s#/system/#$R/system/#g; s#/contents/#$R/contents/#g"
  } > "$T/run.sh"
  [ -n "$BUSYBOX" ] || sed -i 's#"\$BB" #command #g' "$T/run.sh"
  if [ -n "$HALF" ]; then
    sed -i "s#\(\"\$BB\"\|command\) cat \"\$1\"#halfcat \"\$1\"#" "$T/run.sh"
    sed -i "1i halfcat() { case \"\$1\" in *$HALF) head -c 3 \"\$1\" ;; *) command cat \"\$1\" ;; esac; }" "$T/run.sh"
  fi
  # shellcheck disable=SC2086  # a command and its arguments
  if [ -n "$BUSYBOX" ]; then $BUSYBOX ash "$T/run.sh"; else sh "$T/run.sh"; fi > "$R/out" 2>&1
}
P() { echo "$R/system/vendor/cinder/parts"; }
there() { (cd "$(P)" 2>/dev/null && ls -A | LC_ALL=C sort | tr '\n' ' '); }

echo "nothing ticked"
fresh; stage; conf CINDER_LANG_ZH_CN=0; run
check "the folder is empty" "$(there)" ""
check "the folder is 755" "$(stat -c %a "$(P)")" 755

echo "one language ticked"
fresh; stage; conf CINDER_LANG_ZH_CN=1; run
check "its words and its font" "$(there)" "Hans.otf zh-CN.words "
check "a part is 644" "$(stat -c %a "$(P)/zh-CN.words")" 644
check "the file is the staged one" "$(cat "$(P)/zh-CN.words")" "zh-CN.words body "

echo "the shaping library: any script's box brings it, none takes it away"
for box in ARABIC HEBREW DEVANAGARI; do
  fresh; stage; conf "CINDER_FONT_$box=1"; run
  check "$box brings the library" "$(there | grep -o 'libcinder_shape.so')" "libcinder_shape.so"
done
fresh; stage; conf CINDER_FONT_HEBREW=1; run
check "Hebrew: its font and the library" "$(there)" "Hebrew.ttf libcinder_shape.so "
conf CINDER_FONT_HEBREW=0 CINDER_FONT_ARABIC=0 CINDER_FONT_DEVANAGARI=0; run
check "no box, no library" "$(there)" ""

echo "a file with two owners"
fresh; stage; conf CINDER_LANG_ZH_CN=0 CINDER_LANG_JA=1; run
check "the second box alone brings it" "$(there)" "Hans.otf "

echo "update"
fresh; stage; conf CINDER_LANG_ZH_CN=1 CINDER_LANG_DE=1; run
stage new; echo junk > "$(P)/old.words"; echo half > "$(P)/zh-CN.words.tmp"; run
check "new versions, and nothing else in the folder" "$(there)" "Hans.otf de.words zh-CN.words "
check "the words are the new ones" "$(cat "$(P)/de.words")" "de.words body new"

echo "unticked after an install"
conf CINDER_LANG_ZH_CN=0 CINDER_LANG_DE=1; run
check "only the ticked one is left" "$(there)" "de.words "

echo "a copy that stops halfway"
fresh; stage; conf CINDER_LANG_ZH_CN=1; HALF=cinder-part-zh-CN.words; run
check "no half file and no temporary one" "$(there)" "Hans.otf "
check "it warns" "$(grep -c 'zh-CN.words did not copy whole' "$R/out")" 1
HALF=; run; stage new; HALF=cinder-part-zh-CN.words; run
check "the old copy is not replaced by half a new one" "$(cat "$(P)/zh-CN.words")" "zh-CN.words body "
HALF=

echo "no list staged"
fresh; stage; conf CINDER_LANG_ZH_CN=1; run; rm "$R/contents/cinder-parts.list"; conf CINDER_LANG_ZH_CN=0; run
check "nothing changes" "$(there)" "Hans.otf zh-CN.words "
check "it says so" "$(grep -c 'no cinder-parts.list' "$R/out")" 1

echo "a box ticked by default: the answer is the saved one, and yes where there is none"
fresh; stage; saved CINDER_LANG_ZH_CN=0; run
check "no answer for it: installed; a language with none: not" "$(there)" "Theme.ttf "
saved CINDER_THEME_FONTS=0; run
check "saved 0: removed, and not installed again" "$(there)" ""
saved CINDER_THEME_FONTS=1; run
check "saved 1: installed" "$(there)" "Theme.ttf "
fresh; stage; run
check "no saved choices at all: the defaults" "$(there)" "Theme.ttf "

echo "tools/cinder-install.sh: which parts a dev install pushes"
want() {  # want [saved line...] — on a player with no parts yet
  fresh; stage; saved "$@"
  { echo "DIST=$R/dist; CHANNEL=dev; on_player() { false; }; ok() { :; }; warn() { :; }; die() { echo \"die: $*\"; exit 1; }"
    echo "adb() { case \"\$2\" in cat*) cat $R/contents/cinder_components.conf ;; esac; }"
    echo 'push() { basename "$2" >> '"$R/pushed; }"
    awk '/^# 4b\. / {exit} /^# 4a2\. / {f=1} f' "$HERE/../tools/cinder-install.sh"
  } > "$T/want.sh"
  mkdir -p "$R/dist"; cp "$R/contents/cinder-parts.list" "$R/dist/"; cp "$R/contents"/cinder-part-* "$R/dist/"
  : > "$R/pushed"
  bash "$T/want.sh" > "$R/out" 2>&1
  LC_ALL=C sort "$R/pushed" | tr '\n' ' '
}
check "no answer: the default-on one only" "$(want CINDER_LANG_ZH_CN=0)" "Theme.ttf "
check "saved 0: not pushed" "$(want CINDER_THEME_FONTS=0)" ""
check "saved 1, and a ticked language" "$(want CINDER_THEME_FONTS=1 CINDER_LANG_DE=1)" "Theme.ttf de.words "

echo "$pass passed, $fail failed"
[ "$fail" = 0 ]
