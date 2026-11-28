//! Applications for the ISO-DEP target (`isodep`).
//!
//! * `Type4NdefApp`: an NFC Forum Type 4 tag: SELECT the NDEF application (D2760000850101), the
//!   capability container E103 and the NDEF file E104, READ BINARY and UPDATE BINARY.
use crate::isodep::ApduApp;

/// NLEN (2 bytes) + message.
pub const NDEF_FILE_SIZE: usize = 1024;
/// MLe / MLc announced in the capability container.
pub const MAX_READ: usize = 0xF0;

const NDEF_AID: [u8; 7] = [0xD2, 0x76, 0x00, 0x00, 0x85, 0x01, 0x01];

fn sw(resp: &mut [u8], sw1: u8, sw2: u8) -> usize {
    resp[0] = sw1;
    resp[1] = sw2;
    2
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selected {
    None,
    App,
    Cc,
    NdefFile,
}

pub struct Type4NdefApp {
    cc: [u8; 15],
    ndef: [u8; NDEF_FILE_SIZE],
    selected: Selected,
    app_selected: bool,
    updates: usize,
}

impl Type4NdefApp {
    pub fn new() -> Self {
        let cc = [
            0x00,
            0x0F, // CCLEN
            0x20, // mapping version 2.0
            0x00,
            MAX_READ as u8,
            0x00,
            MAX_READ as u8, // MLe, MLc
            0x04,
            0x06,
            0xE1,
            0x04, // NDEF file control TLV: file E104
            (NDEF_FILE_SIZE >> 8) as u8,
            (NDEF_FILE_SIZE & 0xFF) as u8, // maximum NDEF file size
            0x00,
            0x00, // read and write access: open
        ];
        Self {
            cc,
            ndef: [0; NDEF_FILE_SIZE],
            selected: Selected::None,
            app_selected: false,
            updates: 0,
        }
    }

    /// NLEN + message.
    pub fn ndef_file(&self) -> &[u8; NDEF_FILE_SIZE] {
        &self.ndef
    }

    /// Stores `msg` as the NDEF message (NLEN + message). Panics if it does not fit.
    pub fn set_message(&mut self, msg: &[u8]) {
        self.ndef[0] = (msg.len() >> 8) as u8;
        self.ndef[1] = msg.len() as u8;
        self.ndef[2..2 + msg.len()].copy_from_slice(msg);
    }

    pub fn update_count(&self) -> usize {
        self.updates
    }
}

impl Default for Type4NdefApp {
    fn default() -> Self {
        Self::new()
    }
}

impl ApduApp for Type4NdefApp {
    fn reset(&mut self) {
        self.selected = Selected::None;
    }

    fn apdu(&mut self, c: &[u8], resp: &mut [u8]) -> usize {
        let n = c.len();
        if n < 4 || resp.len() < MAX_READ + 2 {
            return sw(resp, 0x67, 0x00);
        }
        if c[0] != 0x00 {
            return sw(resp, 0x6E, 0x00);
        }
        let (ins, p1, p2) = (c[1], c[2], c[3]);

        match ins {
            0xA4 => {
                // SELECT
                let lc = if n > 4 { c[4] as usize } else { 0 };
                if n >= 5 + lc && p1 == 0x04 {
                    // by name: the NDEF application
                    if lc == NDEF_AID.len() && c[5..5 + lc] == NDEF_AID {
                        self.app_selected = true;
                        self.selected = Selected::App;
                        return sw(resp, 0x90, 0x00);
                    }
                    return sw(resp, 0x6A, 0x82);
                }
                if p1 == 0x00 && lc == 2 && n >= 7 && self.app_selected {
                    // by file id
                    let id = (c[5] as u16) << 8 | c[6] as u16;
                    return match id {
                        0xE103 => {
                            self.selected = Selected::Cc;
                            sw(resp, 0x90, 0x00)
                        }
                        0xE104 => {
                            self.selected = Selected::NdefFile;
                            sw(resp, 0x90, 0x00)
                        }
                        _ => sw(resp, 0x6A, 0x82),
                    };
                }
                sw(resp, 0x6A, 0x86)
            }
            0xB0 => {
                // READ BINARY
                if self.selected != Selected::Cc && self.selected != Selected::NdefFile {
                    return sw(resp, 0x69, 0x86);
                }
                if p1 & 0x80 != 0 {
                    return sw(resp, 0x6B, 0x00);
                }
                let off = (p1 as usize) << 8 | p2 as usize;
                let mut le = if n > 4 { c[4] as usize } else { 0 };
                if le == 0 || le > MAX_READ {
                    le = MAX_READ;
                }
                let file: &[u8] = if self.selected == Selected::Cc {
                    &self.cc
                } else {
                    &self.ndef
                };
                if off > file.len() {
                    return sw(resp, 0x6B, 0x00);
                }
                if off + le > file.len() {
                    le = file.len() - off;
                }
                resp[..le].copy_from_slice(&file[off..off + le]);
                resp[le] = 0x90;
                resp[le + 1] = 0x00;
                le + 2
            }
            0xD6 => {
                // UPDATE BINARY
                if self.selected != Selected::NdefFile {
                    return if self.selected == Selected::Cc {
                        sw(resp, 0x69, 0x82)
                    } else {
                        sw(resp, 0x69, 0x86)
                    };
                }
                if p1 & 0x80 != 0 {
                    return sw(resp, 0x6B, 0x00);
                }
                let off = (p1 as usize) << 8 | p2 as usize;
                let lc = if n > 4 { c[4] as usize } else { 0 };
                if n != 5 + lc || lc == 0 || lc > MAX_READ {
                    return sw(resp, 0x67, 0x00);
                }
                if off + lc > NDEF_FILE_SIZE {
                    return sw(resp, 0x6B, 0x00);
                }
                self.ndef[off..off + lc].copy_from_slice(&c[5..5 + lc]);
                self.updates += 1;
                sw(resp, 0x90, 0x00)
            }
            _ => sw(resp, 0x6D, 0x00),
        }
    }
}
