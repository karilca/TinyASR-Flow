//! Pure window lifecycle policy deciding whether a close request hides to tray,
//! minimizes (when no tray is available), or exits the process.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowEvent {
    CloseRequested,
    TrayShowRequested,
    TrayQuitRequested,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAction {
    HideToTray,
    MinimizeNoTray { show_notice: bool },
    RestoreAndFocus,
    AllowClose,
}

#[derive(Debug, Clone)]
pub struct WindowPolicy {
    has_tray: bool,
    quit_confirmed: bool,
    notified_no_tray: bool,
}

impl WindowPolicy {
    pub fn new(has_tray: bool) -> Self {
        Self {
            has_tray,
            quit_confirmed: false,
            notified_no_tray: false,
        }
    }

    pub fn has_tray(&self) -> bool {
        self.has_tray
    }

    pub fn quit_confirmed(&self) -> bool {
        self.quit_confirmed
    }

    pub fn handle(&mut self, event: WindowEvent) -> WindowAction {
        match event {
            WindowEvent::TrayQuitRequested => {
                self.quit_confirmed = true;
                WindowAction::AllowClose
            }
            WindowEvent::TrayShowRequested => WindowAction::RestoreAndFocus,
            WindowEvent::CloseRequested => {
                if self.quit_confirmed {
                    WindowAction::AllowClose
                } else if self.has_tray {
                    WindowAction::HideToTray
                } else {
                    let show_notice = !self.notified_no_tray;
                    self.notified_no_tray = true;
                    WindowAction::MinimizeNoTray { show_notice }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_hides_to_tray_until_quit_is_requested() {
        let mut p = WindowPolicy::new(true);
        assert_eq!(
            p.handle(WindowEvent::CloseRequested),
            WindowAction::HideToTray
        );
        assert_eq!(
            p.handle(WindowEvent::TrayShowRequested),
            WindowAction::RestoreAndFocus
        );
        assert_eq!(
            p.handle(WindowEvent::TrayQuitRequested),
            WindowAction::AllowClose
        );
        assert_eq!(
            p.handle(WindowEvent::CloseRequested),
            WindowAction::AllowClose
        );
    }

    #[test]
    fn close_without_tray_minimizes_and_notifies_once() {
        let mut p = WindowPolicy::new(false);
        assert_eq!(
            p.handle(WindowEvent::CloseRequested),
            WindowAction::MinimizeNoTray { show_notice: true }
        );
        assert_eq!(
            p.handle(WindowEvent::CloseRequested),
            WindowAction::MinimizeNoTray { show_notice: false }
        );
        assert_eq!(
            p.handle(WindowEvent::TrayQuitRequested),
            WindowAction::AllowClose
        );
    }
}
