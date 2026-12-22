#!/bin/bash
# Free homebrew games used as test material.
mkdir -p ../homebrew && cd ../homebrew
get() { curl -fsSL --retry 3 -o "$1.nes" "https://github.com/$2" || echo "ECHEC $1"; }
get nestest christopherpow/nes-test-roms/raw/master/other/nestest.nes &
get nova NovaSquirrel/NovaTheSquirrel/releases/download/v1.0.6a/nova.nes &
get epicki bemxio/epicki-twoj-stary-nes/releases/download/v1.0.0/EpickiTwojStary.nes &
get flappy filipemd/flappy-nes/releases/download/v0.1.0/flappy.nes &
get roborun heaven-hm/roborun-nes/releases/download/1.1/RoboRun-NES_1.1.nes &
get tennis mike42/8bit-table-tennis/releases/download/v1.0/table_tennis_v1.0.nes &
get snake sebastiandine/openNES-Snake/releases/download/v1.0.9/openNES-Snake-1.0.9.nes &
get mire pinobatch/240p-test-mini/releases/download/v0.23/240pee.nes &
get fixers wendelscardua/file-fixers/releases/download/0.1.0/file-fixers.nes &
get stallar wendelscardua/stallar/releases/download/0.1.0/stallar.nes &
wait
printf '\x01' | dd of=roborun.nes bs=1 seek=9 conv=notrunc status=none # European game
