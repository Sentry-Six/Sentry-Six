//! Windows playback only. Scanning, thumbnail generation, exports and
//! command-line checks must never start a software installation.

use crate::{
    decode,
    i18n::{t, tf},
    off_thread_or, open_url,
    player::Player,
    theme, Message,
};
use iced::widget::{button, column, row, text};
use iced::{Alignment, Element, Task};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Only a successful search with no usable registration produces this
/// error. A damaged file or a rejected media type is not a missing codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extension {
    Hevc,
    Av1,
}

impl Extension {
    fn product(self) -> &'static str {
        match self {
            Self::Hevc => "9NMZLZ57R3T7",
            Self::Av1 => "9MVZQVXJBQ9V",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Hevc => "HEVC (H.265)",
            Self::Av1 => "AV1",
        }
    }
}

impl std::fmt::Display for Extension {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&tf("app.decoderUnavailable", &[("codec", self.name()), ("product", self.product())]))
    }
}

impl std::error::Error for Extension {}

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Store(Extension),
    Retry(Extension),
    Checked(Extension, bool),
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Phase {
    #[default]
    New,
    Installing,
    Manual,
    Waiting,
    Available,
}

#[derive(Default)]
pub struct Setup {
    phases: [Phase; 2],
}

impl Setup {
    /// All cameras share one automatic attempt per format per app launch.
    fn begin(&mut self, ext: Extension) -> bool {
        let phase = &mut self.phases[ext as usize];
        if *phase != Phase::New {
            return false;
        }
        *phase = Phase::Installing;
        true
    }

    pub fn ensure(&mut self, player: &Player) -> Task<Message> {
        Task::batch(player.setup_requests().filter(|&ext| self.begin(ext)).map(|ext| check(ext, true)))
    }

    pub fn handle(&mut self, action: Action, player: &mut Player) -> Task<Message> {
        match action {
            Action::Store(ext) if self.phases[ext as usize] == Phase::Manual => {
                open_url(&format!("ms-windows-store://pdp/?ProductId={}", ext.product()));
                self.phases[ext as usize] = Phase::Waiting;
                return check(ext, false);
            }
            Action::Store(_) => {}
            Action::Retry(ext) => player.retry_extension(ext),
            Action::Checked(ext, available) => {
                self.phases[ext as usize] = if available { Phase::Available } else { Phase::Manual };
                if available {
                    player.retry_extension(ext);
                }
            }
        }
        Task::none()
    }

    pub fn controls(&self, ext: Extension) -> Element<'static, Message> {
        let phase = self.phases[ext as usize];
        if matches!(phase, Phase::New | Phase::Installing) {
            return text(format!("{} · {}", ext.name(), t("app.updateInstalling"))).size(12).into();
        }
        let store = if phase == Phase::Waiting { t("ui.settings.checking") } else { "Microsoft Store" };
        let actions = row![
            button(text(store).size(12))
                .style(theme::primary_button)
                .on_press_maybe((phase == Phase::Manual).then_some(Message::CodecSetup(Action::Store(ext)))),
            button(text(t("ui.share.retry")).size(12)).style(theme::secondary_button).on_press(Message::CodecSetup(Action::Retry(ext))),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        column![text(tf("app.codecRequired", &[("codec", ext.name())])).size(12), actions].spacing(5).into()
    }

    /// Software playback works even if Windows requires Store consent.
    /// Keep this optional action off the picture while the video runs.
    pub fn optional_store(&self, ext: Extension) -> Option<Element<'static, Message>> {
        (self.phases[ext as usize] == Phase::Manual).then(|| {
            button(text(format!("{} · Microsoft Store", ext.name())).size(12))
                .style(theme::secondary_button)
                .on_press(Message::CodecSetup(Action::Store(ext)))
                .into()
        })
    }
}

fn check(ext: Extension, automatic: bool) -> Task<Message> {
    let work = move || check_with(automatic, || decode::extension_available(ext), || install(ext));
    Task::perform(off_thread_or(false, work), move |ok| Message::CodecSetup(Action::Checked(ext, ok)))
}

fn check_with(automatic: bool, mut probe: impl FnMut() -> anyhow::Result<bool>, install: impl FnOnce() -> bool) -> bool {
    if automatic {
        match probe() {
            Ok(true) => return true,
            Ok(false) => {}
            Err(_) => return false,
        }
        if !install() {
            return probe().unwrap_or(false);
        }
    }
    // Registration can lag the installer. Give someone using the
    // interactive Store more time, without blocking the UI or playback.
    let until = Instant::now() + Duration::from_secs(if automatic { 10 } else { 120 });
    loop {
        match probe() {
            Ok(true) => return true,
            Ok(false) if Instant::now() < until => std::thread::sleep(Duration::from_secs(2)),
            _ => return false,
        }
    }
}

/// Only the App Installer alias and the exact Microsoft Store product.
/// Don't accept agreements, purchase anything, upgrade or elevate. If
/// consent is needed, let the user handle it in the Store.
fn install(ext: Extension) -> bool {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).filter(|p| p.is_absolute()) else {
        return false;
    };
    let winget = local.join(r"Microsoft\WindowsApps\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\winget.exe");
    let mut child = match Command::new(winget)
        .args(["install", "--id", ext.product(), "--exact", "--source", "msstore", "--silent", "--no-upgrade", "--disable-interactivity"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            log::info!("{} setup unavailable: {e}", ext.name());
            return false;
        }
    };
    let until = Instant::now() + Duration::from_secs(90);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                log::info!("{} setup: {status}", ext.name());
                return status.success();
            }
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(250)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_automatic_request_per_format_even_after_a_denied_install() {
        let mut setup = Setup::default();
        let mut player = Player::new();
        assert_eq!((0..6).filter(|_| setup.begin(Extension::Hevc)).count(), 1);
        let _ = setup.handle(Action::Checked(Extension::Hevc, false), &mut player);
        assert!(!setup.begin(Extension::Hevc));
        assert!(setup.begin(Extension::Av1));
        assert_ne!(Extension::Hevc.product(), Extension::Av1.product());
    }

    #[test]
    fn setup_installs_only_when_a_decoder_is_definitely_missing() {
        let never = || panic!("unexpected installer launch");
        assert!(check_with(true, || Ok(true), never));
        assert!(!check_with(true, || anyhow::bail!("discovery failed"), never));
        // Rechecking after a Store visit must never launch another install.
        assert!(check_with(false, || Ok(true), never));
    }

    #[test]
    fn setup_verifies_activation_and_handles_refusal() {
        for allowed in [true, false] {
            let installed = std::cell::Cell::new(false);
            let mut probes = 0;
            let ready = check_with(
                true,
                || {
                    probes += 1;
                    Ok(installed.get())
                },
                || {
                    installed.set(allowed);
                    allowed
                },
            );
            assert_eq!(probes, 2);
            assert_eq!(ready, allowed);
        }
        // WinGet may report success before Windows can activate a transform.
        let mut answers = [Ok(false), Err(anyhow::anyhow!("activation failed"))].into_iter();
        assert!(!check_with(true, || answers.next().unwrap(), || true));
    }
}
