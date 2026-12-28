//! Agents in the open window: while the person has connected Claude Desktop in this window
//! ("Use with Claude Desktop", [`crate::claude_desktop`]), the window serves its control channel on
//! loopback for `turaexcel-cli mcp --claude-desktop`.
//!
//! The control server, its token and the connection file `turaexcel-cli mcp` finds the window by
//! are the framework's (`craft_automation::agents::AgentLink`). Whether the link runs is
//! TuraExcel's own choice ([`Agents::set_allowed`]): no launcher's app list is read. TuraExcel
//! supplies its agent settings (saved by the app, `options.agents`), runs the requests that arrive
//! with its own control methods (`control::poll_agents`, after the TuraOffice gate in
//! [`crate::claude_desktop::gate`]), and confines their file commands to the Claude folder
//! (`Documents/TuraOffice/Claude/TuraExcel`), or, without one, to the agent folders of the saved
//! settings.

use std::path::PathBuf;
use std::sync::Arc;

use craft_automation::agents::{AgentLink, AgentLinkStatus, AgentSettings, LinkProblem};
use craft_automation::control::{ControlChannel, ControlRequest};
use craft_ui::runtime::windows::WindowHost;
use turaexcel_engine::file_access::AutomationRoots;

/// The control method `turaexcel-cli mcp`'s `agent_folders` tool calls.
pub const FOLDERS_METHOD: &str = "agent.folders";

/// The `agent_folders` answer for the folders agent requests may use now: `null` for a direction
/// they may not use (the folder couldn't be opened, or the link doesn't run).
pub fn folders_answer(roots: &AutomationRoots) -> serde_json::Value {
    let mut folders = craft_control::agents::AgentFolders::default();
    folders.read = roots.read_root().map(std::path::Path::to_path_buf);
    folders.write = roots.write_root().map(std::path::Path::to_path_buf);
    craft_control::agents::folders_answer(&folders)
}

/// Saves the agent settings where `turaexcel-cli mcp` reads them; `Err` says why it couldn't.
pub type SaveFn = Box<dyn Fn(&AgentSettings) -> Result<(), String>>;

/// The agents link of the open window.
pub struct Agents {
    link: AgentLink,
    /// The link may run: Claude Desktop is connected in this window.
    allowed: bool,
    /// Started with `--control`: that channel serves the whole run and isn't gated.
    launched: bool,
    /// The folder Claude Desktop's requests may open from and save to.
    claude_folder: Option<PathBuf>,
    settings: AgentSettings,
    save: SaveFn,
    channel: Option<ControlChannel>,
    /// What agent requests may open and save: nothing until the link runs.
    roots: Arc<AutomationRoots>,
    default_folder: Option<PathBuf>,
}

impl Agents {
    /// The link for the window, keeping its token and connection file in `settings_dir`, naming
    /// `app` (the version string) in the connection file, running while `allowed` (see
    /// [`Self::set_allowed`]) with the saved `settings`; `save` stores the settings when the Agents
    /// page changes them.
    pub fn new(settings_dir: Option<PathBuf>, app: String, allowed: bool, settings: AgentSettings, save: SaveFn) -> Self {
        Self {
            link: AgentLink::new(settings_dir, app),
            allowed,
            launched: false,
            claude_folder: None,
            settings,
            save,
            channel: None,
            roots: AutomationRoots::none(),
            default_folder: craft_control::agents::default_folder("TuraExcel"),
        }
    }

    /// The window was started with `--control`: `server` (the framework's control server, bound to
    /// that port) serves the whole run, Claude Desktop and the settings change nothing, and the Agents
    /// page says the launch options manage it. Its requests are confined like an agent's: to
    /// `folders` when the launch named them (`--automation-read-root`, `--automation-write-root`),
    /// otherwise to the agent folders.
    pub fn launched_with_control(
        mut self,
        server: craft_automation::server::Listening,
        requests: std::sync::mpsc::Receiver<ControlRequest>,
        folders: Option<craft_control::agents::AgentFolders>,
    ) -> Self {
        self.link = AgentLink::from_launch(server);
        self.launched = true;
        self.channel = Some(ControlChannel::new(requests));
        let folders = folders.unwrap_or_else(|| self.folders());
        self.open_roots(&folders);
        self
    }

    /// Opens `folders` as the roots agent requests may use; a folder that can't be opened leaves
    /// no file access and is named on the Agents page.
    fn open_roots(&mut self, folders: &craft_control::agents::AgentFolders) {
        self.roots = match AutomationRoots::new(folders.read.as_deref(), folders.write.as_deref()) {
            Ok(roots) => roots.unwrap_or_else(AutomationRoots::none),
            Err(e) => {
                self.link.note(LinkProblem::App(format!("Agents can't open or save files: {e}")));
                AutomationRoots::none()
            }
        };
    }

    /// `default` replaces the default agent folder (tests).
    pub fn with_default_folder(mut self, default: Option<PathBuf>) -> Self {
        self.default_folder = default;
        self
    }

    /// `folder` is the folder Claude Desktop's requests may use (both ways); it replaces the agent
    /// folders of the settings.
    pub fn with_claude_folder(mut self, folder: Option<PathBuf>) -> Self {
        self.claude_folder = folder;
        self
    }

    /// The folder Claude Desktop's requests may use, if any.
    pub fn claude_folder(&self) -> Option<&std::path::Path> {
        self.claude_folder.as_deref()
    }

    /// Whether the window was started with `--control` (its requests aren't gated).
    pub fn launched(&self) -> bool {
        self.launched
    }

    /// Lets the link run (Claude Desktop connected) or stops it; applied at the next
    /// [`Self::sync`].
    pub fn set_allowed(&mut self, allowed: bool) {
        self.allowed = allowed;
    }

    /// The folders agent requests use: the Claude folder, else the settings' agent folders.
    fn folders(&self) -> craft_control::agents::AgentFolders {
        match &self.claude_folder {
            Some(folder) => {
                let mut f = craft_control::agents::AgentFolders::default();
                f.read = Some(folder.clone());
                f.write = Some(folder.clone());
                f
            }
            None => self.settings.folders_with(self.default_folder.as_deref()),
        }
    }

    /// The saved agent settings.
    pub fn settings(&self) -> &AgentSettings {
        &self.settings
    }

    /// Where the link stands, for the Agents page and `ui.inspect`.
    pub fn status(&self) -> &AgentLinkStatus {
        self.link.status()
    }

    /// Whether agents may use TuraExcel now: Claude Desktop is connected in this window.
    pub fn allowed(&self) -> bool {
        self.allowed
    }

    /// Saves `settings` and applies them on the next [`Self::sync`].
    pub fn set(&mut self, settings: AgentSettings) -> Result<(), String> {
        (self.save)(&settings)?;
        self.settings = settings;
        Ok(())
    }

    /// Brings the link in line with [`Self::allowed`] and the settings: the control server starts, moves
    /// or stops, and the agent folders are opened again when they changed.
    pub fn sync(&mut self, host: &WindowHost) {
        let allowed = self.allowed();
        let update = self.link.sync(allowed.then_some(&self.settings), host);
        if update.stopped {
            self.channel = None;
        }
        if let Some(requests) = update.requests {
            self.channel = Some(ControlChannel::new(requests));
        }
        if !update.changed {
            return;
        }
        if self.link.status().port.is_none() {
            self.roots = AutomationRoots::none();
            return;
        }
        let folders = self.folders();
        if let Some(folder) = &self.claude_folder
            && let Err(e) = std::fs::create_dir_all(folder)
        {
            self.link.note(LinkProblem::App(format!("couldn't create {} ({e})", folder.display())));
        }
        self.open_roots(&folders);
    }

    /// The next agent request to run this frame, with the folders it may use. Requests whose
    /// client stopped waiting are answered and skipped.
    pub fn next_request(&mut self) -> Option<(ControlRequest, Arc<AutomationRoots>)> {
        let request = self.channel.as_mut()?.next_request()?;
        Some((request, self.roots.clone()))
    }

    /// The folders agent requests may open from and save to now.
    pub fn roots(&self) -> &Arc<AutomationRoots> {
        &self.roots
    }
}

impl crate::SheetApp {
    /// Runs one of the app's passes (`logic`, a window's `ui`): while input an agent queued is
    /// still being applied (`SheetApp::agent_input`), confined to that agent's folders, so a key
    /// or click it sent can't save outside them or change the agent settings.
    pub fn with_agent_input<T>(&mut self, pass: impl FnOnce(&mut Self) -> T) -> T {
        let roots = self.agent_input.clone();
        turaexcel_engine::file_access::confine(roots.as_ref(), || pass(self))
    }
}
