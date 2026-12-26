//! Data models for the native MS Studio Panel HTTP bridge and UI tabs.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Active tab inside the single right-hand MS Studio Panel column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum StudioTab {
    #[default]
    Chat,
    Assets,
    Recipes,
    Palettes,
    Settings,
}

/// Active chat backend engine selected in Tab 4 (Settings & Connection).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum ChatEngineKind {
    #[default]
    LocalMcp,
    VercelAi,
    OpenCode,
    ClaudeAgent,
}

impl ChatEngineKind {
    pub(crate) const fn as_api_str(self) -> &'static str {
        match self {
            Self::LocalMcp => "local-studio",
            Self::VercelAi => "vercel-ai",
            Self::OpenCode => "opencode",
            Self::ClaudeAgent => "claude-agent",
        }
    }

    pub(crate) fn from_api_str(value: &str) -> Self {
        match value {
            "vercel-ai" => Self::VercelAi,
            "opencode" => Self::OpenCode,
            "claude-agent" => Self::ClaudeAgent,
            _ => Self::LocalMcp,
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MemoryInfo {
    #[serde(default)]
    pub rss_mb: f64,
    #[serde(default)]
    pub heap_used_mb: f64,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HealthStatus {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub tool_count: usize,
    #[serde(default)]
    pub memory: MemoryInfo,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecipeItem {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub steps_count: usize,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ActionItem {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub suggested_set_name: String,
    #[serde(default)]
    pub relative_path: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct Palette603010 {
    #[serde(default)]
    pub primary_60: String,
    #[serde(default)]
    pub secondary_30: String,
    #[serde(default)]
    pub accent_10: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BrandProfile {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub canvas_background: String,
    #[serde(default)]
    pub primary_text: String,
    #[serde(default)]
    pub secondary_text: String,
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub arabic_font: String,
    #[serde(default)]
    pub default_safe_zone: String,
    #[serde(default)]
    pub palette603010: Palette603010,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FontItem {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub style: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BrainData {
    #[serde(default)]
    pub recipes: Vec<RecipeItem>,
    #[serde(default)]
    pub actions: Vec<ActionItem>,
    #[serde(default)]
    pub brand_profiles: Vec<BrandProfile>,
    #[serde(default)]
    pub fonts: Vec<FontItem>,
    #[serde(default)]
    pub projects: Vec<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChatPreset {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub needs_api_key: bool,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ChatMessage {
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_trace: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub router: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<AssetItem>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ConnectionConfig {
    pub studio_url: String,
    pub control_port: u16,
    pub engine: ChatEngineKind,
    pub preset_id: String,
    pub provider: String,
    pub model: String,
    pub base_url: String,
    pub api_key: String,
    pub opencode_url: String,
}

impl ConnectionConfig {
    pub(crate) fn initial() -> Self {
        fn port(key: &str, default: u16) -> u16 {
            std::env::var(key).ok().and_then(|s| s.parse().ok()).filter(|p| *p > 0).unwrap_or(default)
        }
        Self {
            studio_url: format!("http://127.0.0.1:{}", port("STUDIO_PANEL_PORT", 8080)),
            control_port: port("PHOTOCRAFT_CONTROL_PORT", 7878),
            engine: ChatEngineKind::LocalMcp,
            preset_id: "local-mcp".to_owned(),
            provider: "local".to_owned(),
            model: "local-mcp".to_owned(),
            base_url: String::new(),
            api_key: String::new(),
            opencode_url: "http://127.0.0.1:4096".to_owned(),
        }
    }

    pub(crate) fn apply_preset(&mut self, preset: &ChatPreset) {
        self.preset_id = preset.id.clone();
        self.engine = ChatEngineKind::from_api_str(&preset.engine);
        self.provider = preset.provider.clone();
        self.model = preset.model.clone();
        if self.engine == ChatEngineKind::OpenCode {
            if !preset.base_url.is_empty() {
                self.opencode_url = preset.base_url.clone();
            }
        } else {
            self.base_url = preset.base_url.clone();
        }
    }
}

/// Built-in fallback presets so Tab 4 always offers quick one-click switching even offline.
pub(crate) fn default_chat_presets() -> Vec<ChatPreset> {
    vec![
        ChatPreset {
            id: "local-mcp".into(),
            label: "Local MCP (100% Free)".into(),
            engine: "local-studio".into(),
            provider: "openai".into(),
            base_url: String::new(),
            model: "deterministic-router".into(),
            needs_api_key: false,
            note: "Direct 17-tool MCP router with studio_preflight".into(),
        },
        ChatPreset {
            id: "gemini-free".into(),
            label: "Google Gemini Free Tier".into(),
            engine: "vercel-ai".into(),
            provider: "gemini".into(),
            base_url: String::new(),
            model: "gemini-2.5-flash".into(),
            needs_api_key: true,
            note: "Vercel AI SDK via Google AI Studio free key".into(),
        },
        ChatPreset {
            id: "openrouter-free".into(),
            label: "OpenRouter Free".into(),
            engine: "vercel-ai".into(),
            provider: "openai-compatible".into(),
            base_url: "https://openrouter.ai/api/v1".into(),
            model: "google/gemini-2.0-flash-exp:free".into(),
            needs_api_key: true,
            note: "Vercel AI SDK OpenRouter free tier".into(),
        },
        ChatPreset {
            id: "groq-free".into(),
            label: "Groq Free".into(),
            engine: "vercel-ai".into(),
            provider: "openai-compatible".into(),
            base_url: "https://api.groq.com/openai/v1".into(),
            model: "llama-3.3-70b-versatile".into(),
            needs_api_key: true,
            note: "Vercel AI SDK fast Groq inference".into(),
        },
        ChatPreset {
            id: "github-models".into(),
            label: "GitHub Models".into(),
            engine: "vercel-ai".into(),
            provider: "openai-compatible".into(),
            base_url: "https://models.inference.ai.azure.com".into(),
            model: "gpt-4o-mini".into(),
            needs_api_key: true,
            note: "Vercel AI SDK via GitHub Models PAT".into(),
        },
        ChatPreset {
            id: "ollama-local".into(),
            label: "Ollama Local".into(),
            engine: "vercel-ai".into(),
            provider: "openai-compatible".into(),
            base_url: "http://127.0.0.1:11434/v1".into(),
            model: "qwen2.5:7b".into(),
            needs_api_key: false,
            note: "Local Ollama OpenAI-compatible server".into(),
        },
        ChatPreset {
            id: "opencode-local".into(),
            label: "OpenCode SDK (Local)".into(),
            engine: "opencode".into(),
            provider: "opencode".into(),
            base_url: "http://127.0.0.1:4096".into(),
            model: String::new(),
            needs_api_key: false,
            note: "Connects directly to local opencode.exe server".into(),
        },
    ]
}

/// Request sent from the UI thread to the background HTTP worker.
pub(crate) enum WorkerRequest {
    SyncAll { studio_url: String, control_port: u16 },
    SendChat { studio_url: String, payload: Value },
    CallMcp { studio_url: String, label: String, tool: String, args: Value },
    AnalyzeReference { studio_url: String, file_path: String },
    LoadDesignMd { studio_url: String, project_slug: String },
    SaveDesignMd { studio_url: String, project_slug: String, content: String },
    SaveTaste { studio_url: String, payload: Value },
    Extension { studio_url: String, action: ExtensionAction },
}

/// Typed requests for the newer Studio API surface.
pub(crate) enum ExtensionAction {
    SearchAssets { query: String, category: String },
    InsertAsset { asset: AssetItem, remove_background: bool },
    RemoveObject { payload: Value },
    RunSubjectCutout,
    ListMcpServers,
    AddMcpServer { server: McpServerConfig },
    DeleteMcpServer { id: String },
    ToggleMcpServer { id: String, enabled: bool },
    TestClaudeAgent { profile: String, base_url: String },
    SaveSecrets { secrets: SecretSettings },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ExtensionActionKind {
    SearchAssets,
    InsertAsset,
    RemoveObject,
    RunSubjectCutout,
    ListMcpServers,
    AddMcpServer,
    DeleteMcpServer,
    ToggleMcpServer,
    TestClaudeAgent,
    SaveSecrets,
}

impl ExtensionAction {
    pub(crate) const fn kind(&self) -> ExtensionActionKind {
        match self {
            Self::SearchAssets { .. } => ExtensionActionKind::SearchAssets,
            Self::InsertAsset { .. } => ExtensionActionKind::InsertAsset,
            Self::RemoveObject { .. } => ExtensionActionKind::RemoveObject,
            Self::RunSubjectCutout => ExtensionActionKind::RunSubjectCutout,
            Self::ListMcpServers => ExtensionActionKind::ListMcpServers,
            Self::AddMcpServer { .. } => ExtensionActionKind::AddMcpServer,
            Self::DeleteMcpServer { .. } => ExtensionActionKind::DeleteMcpServer,
            Self::ToggleMcpServer { .. } => ExtensionActionKind::ToggleMcpServer,
            Self::TestClaudeAgent { .. } => ExtensionActionKind::TestClaudeAgent,
            Self::SaveSecrets { .. } => ExtensionActionKind::SaveSecrets,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExtensionStatus {
    Ok,
    BackendUpgradeRequired,
    HttpError,
    TransportError,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub(crate) struct AssetItem {
    #[serde(default)]
    pub id: String,
    #[serde(default, alias = "title")]
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default, alias = "assetUrl", alias = "url")]
    pub image_url: String,
    #[serde(default)]
    pub thumbnail_url: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub metadata: Value,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub(crate) struct McpServerConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub transport: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Default)]
pub(crate) struct SecretSettings {
    pub anthropic_auth_token: Option<String>,
    pub decision_model: Option<String>,
    pub gemini_api_key: Option<String>,
    pub pexels_api_key: Option<String>,
    pub pixabay_api_key: Option<String>,
}

/// Response delivered back from the background HTTP worker to the UI thread.
#[derive(Clone, Debug)]
pub(crate) enum WorkerEvent {
    SyncComplete {
        studio_online: bool,
        control_online: bool,
        health: Option<HealthStatus>,
        brain: Option<BrainData>,
        presets: Option<Vec<ChatPreset>>,
        error: Option<String>,
    },
    ChatReply {
        ok: bool,
        reply: String,
        tool_trace: Vec<String>,
        router: String,
        assets: Vec<AssetItem>,
        preflight_note: Option<String>,
    },
    McpResult {
        label: String,
        ok: bool,
        summary: String,
    },
    ReferenceAnalyzed {
        ok: bool,
        summary: String,
        raw_data: Option<Value>,
        swatches: Vec<String>,
    },
    DesignLoaded {
        project_slug: String,
        ok: bool,
        content: String,
        error: Option<String>,
    },
    DesignSaved {
        ok: bool,
        message: String,
    },
    TasteSaved {
        ok: bool,
        message: String,
    },
    ExtensionResult {
        action: ExtensionActionKind,
        status: ExtensionStatus,
        data: Option<Value>,
        message: String,
    },
}
