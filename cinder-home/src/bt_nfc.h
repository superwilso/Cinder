// bt_nfc.h — Bluetooth: NFC tap-to-pair, as the rest of the shell calls it (bt_nfc.cpp).
// All of it is called on the render thread.
#pragma once

#include <string>
#include <vector>

// Every frame: arm the reader while the radio is on, pause it behind a dark screen.
void nfc_tick();
// True once for each tap the reader has seen.
bool nfc_tapped();
// Hand over the tapped address and name. Empty if there was none.
void nfc_take_tap(std::vector<unsigned char>& addr, std::string& name);
// The address a tap asked us to connect once it is paired. Empty = nothing pending.
const std::vector<unsigned char>& nfc_connect_after_pair();
void nfc_set_connect_after_pair(const std::vector<unsigned char>& addr);
