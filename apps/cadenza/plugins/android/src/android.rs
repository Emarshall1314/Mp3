use serde::Deserialize;
use tauri::Runtime;
use tauri::plugin::{PluginHandle, mobile::PluginInvokeError};

/// Storage access and the folder picker. Calls block until the user answers, so make them off
/// the main thread (async commands).
#[derive(Debug)]
pub struct Storage<R: Runtime>(pub(crate) PluginHandle<R>);

#[derive(Deserialize)]
struct Access {
    granted: bool,
}

/// What the speech recogniser heard.
#[derive(Debug, Clone, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Heard {
    pub text: Option<String>,
    #[serde(default)]
    pub alternatives: Vec<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub on_device: bool,
}

#[derive(Deserialize)]
struct Folder {
    path: Option<String>,
}

impl<R: Runtime> Storage<R> {
    /// Whether Cadenza can read music folders.
    pub fn has_access(&self) -> Result<bool, PluginInvokeError> {
        Ok(self
            .0
            .run_mobile_plugin::<Access>("storageAccess", ())?
            .granted)
    }

    /// Asks for access (the system's settings page or permission prompt); true once granted.
    pub fn request_access(&self) -> Result<bool, PluginInvokeError> {
        Ok(self
            .0
            .run_mobile_plugin::<Access>("requestStorageAccess", ())?
            .granted)
    }

    /// The system folder picker. `None` if cancelled; an error if the folder isn't on local
    /// storage (a cloud provider's folder has no file path).
    pub fn pick_folder(&self) -> Result<Option<String>, PluginInvokeError> {
        Ok(self.0.run_mobile_plugin::<Folder>("pickFolder", ())?.path)
    }

    /// Listens once with the system speech recogniser (asks for the microphone first).
    pub fn listen(&self) -> Result<Heard, PluginInvokeError> {
        self.0.run_mobile_plugin::<Heard>("listen", ())
    }

    /// Turns the on-device wake word on or off (asks for the microphone first). Errors if the
    /// permission is refused.
    pub fn wake_word(&self, on: bool) -> Result<(), PluginInvokeError> {
        #[derive(serde::Serialize)]
        struct Args {
            on: bool,
        }
        self.0
            .run_mobile_plugin::<serde::de::IgnoredAny>("wakeWord", Args { on })?;
        Ok(())
    }

    /// Listens for the wake word again after a command.
    pub fn wake_resume(&self) -> Result<(), PluginInvokeError> {
        self.0
            .run_mobile_plugin::<serde::de::IgnoredAny>("wakeResume", ())?;
        Ok(())
    }

    /// Whether the phone's assistant button (hold the power button) opened Cadenza since last
    /// asked; asking clears it.
    pub fn take_assist(&self) -> Result<bool, PluginInvokeError> {
        #[derive(serde::Deserialize)]
        struct Out {
            pending: bool,
        }
        Ok(self.0.run_mobile_plugin::<Out>("takeAssist", ())?.pending)
    }

    /// Whether Cadenza is the phone's digital assistant app.
    pub fn assistant_status(&self) -> Result<bool, PluginInvokeError> {
        #[derive(serde::Deserialize)]
        struct Out {
            held: bool,
        }
        Ok(self.0.run_mobile_plugin::<Out>("assistantStatus", ())?.held)
    }

    /// The last assistant-button presses, step by step, oldest first.
    pub fn assistant_log(&self) -> Result<Vec<String>, PluginInvokeError> {
        #[derive(serde::Deserialize)]
        struct Out {
            lines: Vec<String>,
        }
        Ok(self.0.run_mobile_plugin::<Out>("assistantLog", ())?.lines)
    }

    /// Adds a step the app took on an assistant press to that log.
    pub fn assistant_note(&self, step: &str) -> Result<(), PluginInvokeError> {
        #[derive(serde::Serialize)]
        struct Args<'a> {
            step: &'a str,
        }
        self.0
            .run_mobile_plugin::<serde::de::IgnoredAny>("assistantNote", Args { step })?;
        Ok(())
    }

    /// Opens Android's default-apps settings, where the digital assistant app is chosen.
    pub fn open_assistant_settings(&self) -> Result<(), PluginInvokeError> {
        self.0
            .run_mobile_plugin::<serde::de::IgnoredAny>("openAssistantSettings", ())?;
        Ok(())
    }

    /// Says a short reply with the system's text-to-speech; returns once it has been said.
    pub fn speak(&self, text: &str) -> Result<(), PluginInvokeError> {
        #[derive(serde::Serialize)]
        struct Args<'a> {
            text: &'a str,
        }
        self.0
            .run_mobile_plugin::<serde::de::IgnoredAny>("speak", Args { text })?;
        Ok(())
    }

    /// Stops a reply mid-sentence.
    pub fn stop_speaking(&self) -> Result<(), PluginInvokeError> {
        self.0
            .run_mobile_plugin::<serde::de::IgnoredAny>("stopSpeaking", ())?;
        Ok(())
    }

    /// Ends listening early; the result still arrives on `listen`.
    pub fn stop_listening(&self) -> Result<(), PluginInvokeError> {
        self.0
            .run_mobile_plugin::<serde::de::IgnoredAny>("stopListening", ())?;
        Ok(())
    }

    /// Sends the app to the background (as the system's back does from an app's first screen)
    /// without finishing it, so playback carries on.
    pub fn to_background(&self) -> Result<(), PluginInvokeError> {
        self.0
            .run_mobile_plugin::<serde::de::IgnoredAny>("toBackground", ())?;
        Ok(())
    }
}
