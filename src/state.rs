//! Plugin state: the V-60HD pool, the keys on the deck, and the open inspectors.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use roland_rs::devices::v60hd::{PanelStatus, TallyColor};
use streamdeck_plugin::{async_trait, CommandSender, PluginService, Target};
use tokio::sync::mpsc;
use tokio::sync::oneshot;

use crate::actions::{
    build_job, Gesture, AUTO, COMPOSITION, CUT, SELECT_AUX, SELECT_PGM, SELECT_PST,
};
use crate::pool::{ConnectionStatus, EndpointKey, Pool, Work};
use crate::settings::{ActionSettings, EndpointInfo, PiMessage, PiOut};
use crate::tally::{image_data_uri, LightBinding, TallyLight};

type StatusEvent = (EndpointKey, ConnectionStatus);
type IdleEvent = (EndpointKey, u64);
type TallyEvent = (EndpointKey, Vec<(u8, TallyColor)>);
type PanelEvent = (EndpointKey, PanelStatus);

#[derive(Clone)]
struct KeyWatch {
    endpoint: Option<EndpointKey>,
    binding: LightBinding,
}

struct Inner {
    pool: Mutex<Pool>,
    open_pi: Mutex<HashMap<String, String>>,
    watches: Mutex<HashMap<String, KeyWatch>>,
    tally_states: Mutex<HashMap<EndpointKey, [TallyColor; 8]>>,
    panel_states: Mutex<HashMap<EndpointKey, PanelStatus>>,
    last_light: Mutex<HashMap<String, Option<TallyLight>>>,
    sender: Mutex<Option<CommandSender>>,
    status_rx: Mutex<Option<mpsc::UnboundedReceiver<StatusEvent>>>,
    idle_rx: Mutex<Option<mpsc::UnboundedReceiver<IdleEvent>>>,
    tally_rx: Mutex<Option<mpsc::UnboundedReceiver<TallyEvent>>>,
    panel_rx: Mutex<Option<mpsc::UnboundedReceiver<PanelEvent>>>,
}

/// Shared plugin state handed to every action.
#[derive(Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

impl Default for AppState {
    fn default() -> Self {
        let (status_tx, status_rx) = mpsc::unbounded_channel();
        let (idle_tx, idle_rx) = mpsc::unbounded_channel();
        let (tally_tx, tally_rx) = mpsc::unbounded_channel();
        let (panel_tx, panel_rx) = mpsc::unbounded_channel();
        Self {
            inner: Arc::new(Inner {
                pool: Mutex::new(Pool::new(status_tx, idle_tx, tally_tx, panel_tx)),
                open_pi: Mutex::new(HashMap::new()),
                watches: Mutex::new(HashMap::new()),
                tally_states: Mutex::new(HashMap::new()),
                panel_states: Mutex::new(HashMap::new()),
                last_light: Mutex::new(HashMap::new()),
                sender: Mutex::new(None),
                status_rx: Mutex::new(Some(status_rx)),
                idle_rx: Mutex::new(Some(idle_rx)),
                tally_rx: Mutex::new(Some(tally_rx)),
                panel_rx: Mutex::new(Some(panel_rx)),
            }),
        }
    }
}

#[async_trait]
impl PluginService for AppState {
    async fn start(&self, sender: CommandSender) -> streamdeck_plugin::Result<()> {
        *self.inner.sender.lock().unwrap() = Some(sender);
        let state = self.clone();
        tokio::spawn(async move { state.pump().await });
        Ok(())
    }
}

impl AppState {
    fn out(&self) -> Option<CommandSender> {
        self.inner.sender.lock().unwrap().clone()
    }

    /// Drains the pool events the old `select!` loop used to handle.
    async fn pump(&self) {
        let status_rx = self.inner.status_rx.lock().unwrap().take();
        let idle_rx = self.inner.idle_rx.lock().unwrap().take();
        let tally_rx = self.inner.tally_rx.lock().unwrap().take();
        let panel_rx = self.inner.panel_rx.lock().unwrap().take();
        let (Some(mut status_rx), Some(mut idle_rx), Some(mut tally_rx), Some(mut panel_rx)) =
            (status_rx, idle_rx, tally_rx, panel_rx)
        else {
            return;
        };
        loop {
            tokio::select! {
                status = status_rx.recv() => {
                    let Some((key, status)) = status else { break };
                    self.on_status(key, status);
                }
                idle = idle_rx.recv() => {
                    let Some((key, generation)) = idle else { break };
                    self.inner.pool.lock().unwrap().apply_idle(key, generation);
                }
                tally = tally_rx.recv() => {
                    let Some((key, updates)) = tally else { break };
                    self.on_tally(key, updates);
                }
                panel = panel_rx.recv() => {
                    let Some((key, panel)) = panel else { break };
                    self.on_panel(key, panel);
                }
            }
        }
    }

    pub fn log(&self, message: &str) {
        if let Some(sender) = self.out() {
            let _ = sender.log_message(message);
        }
    }

    pub fn watch_key(&self, action: &str, context: &str, settings: &ActionSettings) {
        let endpoint = EndpointKey::from_settings(settings);
        let binding = LightBinding::from_action(action, settings);
        self.inner
            .pool
            .lock()
            .unwrap()
            .pin(context, endpoint.clone());
        self.inner
            .watches
            .lock()
            .unwrap()
            .insert(context.to_string(), KeyWatch { endpoint, binding });
        self.refresh_tally_image(context);
    }

    pub fn unwatch_key(&self, context: &str) {
        self.inner.watches.lock().unwrap().remove(context);
        self.inner.last_light.lock().unwrap().remove(context);
        self.set_image(context, None);
        self.inner.pool.lock().unwrap().unpin(context);
    }

    pub fn pi_opened(&self, action: &str, context: &str) {
        self.inner
            .open_pi
            .lock()
            .unwrap()
            .insert(context.to_string(), action.to_string());
        let known = self
            .inner
            .pool
            .lock()
            .unwrap()
            .status_for_context(context)
            .is_some();
        if !known {
            if let Some(sender) = self.out() {
                let _ = sender.get_settings(context, None);
            }
        }
        self.push_status(context);
    }

    pub fn pi_closed(&self, context: &str) {
        self.inner.open_pi.lock().unwrap().remove(context);
    }

    pub fn on_pi_message(&self, action: &str, context: &str, payload: PiMessage) {
        if payload.property_inspector.as_deref() == Some("propertyInspectorConnected") {
            self.inner
                .open_pi
                .lock()
                .unwrap()
                .insert(context.to_string(), action.to_string());
            self.push_status(context);
            return;
        }
        if payload.command.as_deref() == Some("test_connection") {
            self.start_ver_test(context, payload);
        }
    }

    fn start_ver_test(&self, context: &str, payload: PiMessage) {
        let host = payload.host.unwrap_or_default();
        let host = host.trim().to_string();
        if host.is_empty() {
            self.push_status_value(context, "Enter a host".to_string());
            return;
        }
        self.push_status_value(context, "Testing…".to_string());
        let state = self.clone();
        let context = context.to_string();
        tokio::spawn(async move {
            let status = match ver_probe(&host).await {
                Ok((product, version)) => format!("Connected ({product} {version})"),
                Err(e) => format!("Failed ({e})"),
            };
            state.push_status_value(&context, status);
        });
    }

    fn on_tally(&self, key: EndpointKey, updates: Vec<(u8, TallyColor)>) {
        {
            let mut states = self.inner.tally_states.lock().unwrap();
            let slot = states.entry(key.clone()).or_insert([TallyColor::Dark; 8]);
            for (index, state) in updates {
                if let Some(entry) = slot.get_mut(index as usize) {
                    *entry = state;
                }
            }
        }
        self.refresh_endpoint_images(&key);
    }

    fn on_panel(&self, key: EndpointKey, panel: PanelStatus) {
        self.inner
            .panel_states
            .lock()
            .unwrap()
            .insert(key.clone(), panel);
        self.refresh_endpoint_images(&key);
    }

    fn refresh_endpoint_images(&self, key: &EndpointKey) {
        let contexts = self.inner.pool.lock().unwrap().contexts_for(key);
        for context in contexts {
            self.refresh_tally_image(&context);
        }
    }

    fn refresh_tally_image(&self, context: &str) {
        let watch = self.inner.watches.lock().unwrap().get(context).cloned();
        let Some(watch) = watch else {
            return;
        };
        let (tally, panel) = {
            let tally_states = self.inner.tally_states.lock().unwrap();
            let panel_states = self.inner.panel_states.lock().unwrap();
            let tally = watch
                .endpoint
                .as_ref()
                .and_then(|endpoint| tally_states.get(endpoint))
                .copied();
            let panel = watch
                .endpoint
                .as_ref()
                .and_then(|endpoint| panel_states.get(endpoint))
                .copied();
            (tally, panel)
        };
        let light = watch.binding.light(tally.as_ref(), panel.as_ref());
        {
            let last = self.inner.last_light.lock().unwrap();
            if last.get(context) == Some(&light) {
                return;
            }
        }
        self.inner
            .last_light
            .lock()
            .unwrap()
            .insert(context.to_string(), light);
        self.set_image(context, light.map(image_data_uri));
    }

    fn on_status(&self, key: EndpointKey, status: ConnectionStatus) {
        let contexts = {
            let mut pool = self.inner.pool.lock().unwrap();
            pool.set_status(key.clone(), status.clone());
            pool.contexts_for(&key)
        };
        if matches!(status, ConnectionStatus::Retrying { .. }) {
            self.inner.tally_states.lock().unwrap().remove(&key);
            self.inner.panel_states.lock().unwrap().remove(&key);
            self.refresh_endpoint_images(&key);
        }
        for context in contexts {
            self.push_status_value(&context, status.label());
        }
    }

    pub fn push_status(&self, context: &str) {
        let label = self
            .inner
            .pool
            .lock()
            .unwrap()
            .status_for_context(context)
            .map(ConnectionStatus::label)
            .unwrap_or_else(|| "Not connected".to_string());
        self.push_status_value(context, label);
    }

    fn push_status_value(&self, context: &str, label: String) {
        let known = self.inner.open_pi.lock().unwrap().contains_key(context);
        if !known {
            return;
        }
        let endpoints: Vec<EndpointInfo> = self
            .inner
            .pool
            .lock()
            .unwrap()
            .endpoint_list()
            .into_iter()
            .map(|(key, status)| EndpointInfo {
                host: key.host,
                status,
            })
            .collect();
        self.to_pi(context, &PiOut::state(label, endpoints));
    }

    pub fn run_action(
        &self,
        action: &str,
        context: &str,
        settings: &ActionSettings,
        gesture: Gesture,
    ) {
        let job = match build_job(action, settings, gesture) {
            Ok(Some(job)) => job,
            Ok(None) => return,
            Err(e) => {
                self.log(&e);
                if gesture == Gesture::Down {
                    self.alert(context);
                }
                return;
            }
        };
        let Some(key) = EndpointKey::from_settings(settings) else {
            if gesture == Gesture::Down {
                self.alert(context);
            }
            return;
        };
        let tx = self.inner.pool.lock().unwrap().sender(&key);
        let state = self.clone();
        let context = context.to_string();
        let show_feedback = gesture == Gesture::Down;
        let skip_ok = matches!(
            action,
            SELECT_PGM | SELECT_PST | SELECT_AUX | COMPOSITION | CUT | AUTO
        );
        tokio::spawn(async move {
            let (reply_tx, reply_rx) = oneshot::channel();
            if tx
                .send(Work::Exec {
                    job,
                    reply: reply_tx,
                })
                .is_err()
            {
                if show_feedback {
                    state.alert(&context);
                }
                return;
            }
            match reply_rx.await {
                Ok(Ok(())) => {
                    if show_feedback && !skip_ok {
                        state.ok(&context);
                    }
                }
                Ok(Err(e)) => {
                    state.log(&e);
                    if show_feedback {
                        state.alert(&context);
                    }
                }
                Err(_) => {
                    if show_feedback {
                        state.alert(&context);
                    }
                }
            }
        });
    }

    fn set_image(&self, context: &str, image: Option<String>) {
        if let Some(sender) = self.out() {
            let _ = sender.set_image(context, image.as_deref(), Target::HardwareAndSoftware, None);
        }
    }

    fn ok(&self, context: &str) {
        if let Some(sender) = self.out() {
            let _ = sender.show_ok(context);
        }
    }

    fn alert(&self, context: &str) {
        if let Some(sender) = self.out() {
            let _ = sender.show_alert(context);
        }
    }

    fn to_pi(&self, context: &str, payload: &PiOut) {
        if let Some(sender) = self.out() {
            if let Ok(value) = serde_json::to_value(payload) {
                let _ = sender.send_to_property_inspector(context, &value);
            }
        }
    }
}

async fn ver_probe(host: &str) -> Result<(String, String), String> {
    let mut client = roland_rs::AsyncV60HdClient::connect(host)
        .await
        .map_err(|e| e.to_string())?;
    client.ver().await.map_err(|e| e.to_string())
}
