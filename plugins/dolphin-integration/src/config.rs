//! Dolphin's settings for a session, written before it starts: its own
//! folder is a new one each time, with the user's saves put in it.

use std::path::Path;

use crate::{game::Console, pads::PADS};

/// The pipe player `n` (0 first) is read from, in Dolphin's `Pipes`.
pub fn pipe(n: u8) -> String {
    format!("pad{}", n + 1)
}

/// Where Dolphin looks for pipes, states and saves, in its folder.
pub const PIPES: &str = "Pipes";
pub const STATES: &str = "StateSaves";

/// A pad in a port, or a memory card in a slot, by Dolphin's numbers.
const STANDARD_CONTROLLER: u8 = 6;
const GCI_FOLDER: u8 = 8;
/// An emulated Wii Remote.
const EMULATED: u8 = 1;

/// Each GameCube control, and what of a pipe it is.
const GAMECUBE: &[(&str, &str)] = &[
    ("Buttons/A", "Button A"),
    ("Buttons/B", "Button B"),
    ("Buttons/X", "Button X"),
    ("Buttons/Y", "Button Y"),
    ("Buttons/Z", "Button Z"),
    ("Buttons/Start", "Button START"),
    ("D-Pad/Up", "Button D_UP"),
    ("D-Pad/Down", "Button D_DOWN"),
    ("D-Pad/Left", "Button D_LEFT"),
    ("D-Pad/Right", "Button D_RIGHT"),
    ("Main Stick/Up", "Axis MAIN Y +"),
    ("Main Stick/Down", "Axis MAIN Y -"),
    ("Main Stick/Left", "Axis MAIN X -"),
    ("Main Stick/Right", "Axis MAIN X +"),
    ("C-Stick/Up", "Axis C Y +"),
    ("C-Stick/Down", "Axis C Y -"),
    ("C-Stick/Left", "Axis C X -"),
    ("C-Stick/Right", "Axis C X +"),
    ("Triggers/L", "Button L"),
    ("Triggers/R", "Button R"),
    ("Triggers/L-Analog", "Axis L +"),
    ("Triggers/R-Analog", "Axis R +"),
];

/// Each of a Wii Remote's and its Nunchuk's.
const WII: &[(&str, &str)] = &[
    ("Buttons/A", "Button A"),
    ("Buttons/B", "Button B"),
    ("Buttons/1", "Button X"),
    ("Buttons/2", "Button Y"),
    ("Buttons/-", "Button Z"),
    ("Buttons/+", "Button START"),
    ("Buttons/Home", "Button L"),
    ("D-Pad/Up", "Button D_UP"),
    ("D-Pad/Down", "Button D_DOWN"),
    ("D-Pad/Left", "Button D_LEFT"),
    ("D-Pad/Right", "Button D_RIGHT"),
    ("Shake/X", "Button R"),
    ("Shake/Y", "Button R"),
    ("Shake/Z", "Button R"),
    ("IR/Up", "Axis C Y +"),
    ("IR/Down", "Axis C Y -"),
    ("IR/Left", "Axis C X -"),
    ("IR/Right", "Axis C X +"),
    ("Nunchuk/Stick/Up", "Axis MAIN Y +"),
    ("Nunchuk/Stick/Down", "Axis MAIN Y -"),
    ("Nunchuk/Stick/Left", "Axis MAIN X -"),
    ("Nunchuk/Stick/Right", "Axis MAIN X +"),
    ("Nunchuk/Buttons/C", "Axis L +"),
    ("Nunchuk/Buttons/Z", "Axis R +"),
];

fn lines(of: impl IntoIterator<Item = (String, String)>) -> String {
    of.into_iter().map(|(key, value)| format!("{key} = {value}\n")).collect()
}

fn bound(to: &[(&str, &str)]) -> String {
    lines(to.iter().map(|(control, input)| ((*control).to_owned(), format!("`{input}`"))))
}

/// The files of `Config`, by name.
pub fn files(console: Console) -> Vec<(&'static str, String)> {
    let wide = u8::from(console == Console::Wii);
    // A Wii game may take the Remotes or the GameCube's pads: the Remotes
    // have the pipes there.
    let ports = if console == Console::GameCube { STANDARD_CONTROLLER } else { 0 };
    let ports: String = (0..PADS).map(|n| format!("SIDevice{n} = {ports}\n")).collect();
    let main = format!(
        "[General]\nShowLag = False\n\
         [Analytics]\nPermissionAsked = True\nEnabled = False\n\
         [AutoUpdate]\nUpdateTrack =\n\
         [Interface]\nConfirmStop = False\nUsePanicHandlers = False\nOnScreenDisplayMessages = False\n\
         [Display]\nFullscreen = False\nDisableScreenSaver = False\n\
         [Core]\nGFXBackend = OGL\nCPUThread = True\nEnableCheats = False\nWiiSDCard = False\n\
         SlotA = {GCI_FOLDER}\nSlotB = 255\n{ports}\
         [Input]\nBackgroundInput = True\n\
         [DSP]\nBackend = ALSA\nVolume = 100\n"
    );
    let console = format!("[General]\n[IPL]\nWidescreen = {wide}\n");
    let picture = "[Settings]\nAspectRatio = 0\nInternalResolution = 1\nMSAA = 1\n\
                   ShaderCompilationMode = 0\nWaitForShadersBeforeStarting = False\n[Hardware]\nVSync = False\n";
    let pads = (0..PADS).map(|n| {
        let device = format!("Device = Pipe/0/{}\n", pipe(n));
        (format!("[GCPad{}]\n{device}{}", n + 1, bound(GAMECUBE)), n)
    });
    let pads: String = pads.map(|(pad, _)| pad).collect();
    let remotes: String = (0..PADS)
        .map(|n| {
            // Only the first is there: a game takes each one there for a player.
            let source = if n == 0 { EMULATED } else { 0 };
            let device = format!("Device = Pipe/0/{}\nSource = {source}\nExtension = Nunchuk\n", pipe(n));
            format!("[Wiimote{}]\n{device}{}", n + 1, bound(WII))
        })
        .collect();
    vec![
        ("Dolphin.ini", main),
        ("SYSCONF.ini", console),
        ("GFX.ini", picture.into()),
        ("GCPadNew.ini", pads),
        ("WiimoteNew.ini", remotes),
    ]
}

/// Writes them in Dolphin's folder `at`, with the folders it expects.
pub fn write(at: &Path, console: Console) -> std::io::Result<()> {
    for folder in ["Config", PIPES, STATES, "Cache"] {
        std::fs::create_dir_all(at.join(folder))?;
    }
    for (name, text) in files(console) {
        std::fs::write(at.join("Config").join(name), text)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pads::BUTTONS;

    fn of(console: Console, name: &str) -> String {
        files(console).into_iter().find(|(n, _)| *n == name).unwrap().1
    }

    #[test]
    fn every_control_is_an_input_a_pipe_has_and_no_button_of_one_is_left_out() {
        for bound in [GAMECUBE, WII] {
            let buttons: Vec<&str> = bound.iter().filter_map(|(_, i)| i.strip_prefix("Button ")).collect();
            assert!(buttons.iter().all(|b| BUTTONS.contains(b)));
            assert!(BUTTONS.iter().all(|b| buttons.contains(b)), "{buttons:?}");
            let axes = bound.iter().filter_map(|(_, i)| i.strip_prefix("Axis "));
            let known = ["L +", "R +"]
                .into_iter()
                .chain(["MAIN X +", "MAIN X -", "MAIN Y +", "MAIN Y -", "C X +", "C X -", "C Y +", "C Y -"]);
            let known: Vec<&str> = known.collect();
            assert!(axes.into_iter().all(|a| known.contains(&a)));
        }
    }

    #[test]
    fn it_reports_nothing_and_keeps_saves_as_files() {
        for console in [Console::GameCube, Console::Wii] {
            let main = of(console, "Dolphin.ini");
            assert!(main.contains("[Analytics]\nPermissionAsked = True\nEnabled = False\n"));
            assert!(main.contains("SlotA = 8\n"));
        }
    }

    #[test]
    fn four_can_play_each_from_their_own_pipe() {
        let pads = of(Console::GameCube, "GCPadNew.ini");
        for n in 0..PADS {
            assert!(pads.contains(&format!("[GCPad{}]\nDevice = Pipe/0/{}\n", n + 1, pipe(n))));
        }
        assert_eq!(of(Console::GameCube, "Dolphin.ini").matches("= 6\n").count(), 4);
    }
}
