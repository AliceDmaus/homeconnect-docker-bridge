//! Presets: a programme with its options, saved under a name per appliance ("Towels: Cotton 60 °C,
//! 1400 rpm, extra rinse") and started in one frame from the web UI or a Home Assistant button.
//!
//! A preset is taken from what the appliance holds at the moment it is saved, so the combination is
//! one the appliance has already accepted. It stores feature keys and raw member values, never a
//! uid, so it survives a re-onboarded profile.
//!
//! Kept in `presets.json` beside the configuration file, which on the add-on is `/data`, so a Home
//! Assistant backup carries it. Every change is written at once (to a temporary file, then
//! renamed) and announced on [`PresetStore::changes`], which the MQTT bridge watches to re-announce
//! the device with its preset buttons.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use parking_lot::Mutex;

use crate::types::Preset;

/// Every device's presets, by slug.
type Table = BTreeMap<String, Vec<Preset>>;

/// The presets of every appliance, and where they are kept.
#[derive(Debug)]
pub struct PresetStore {
    path: Option<PathBuf>,
    table: Mutex<Table>,
    changes: tokio::sync::watch::Sender<u64>,
}

/// Why a preset could not be stored.
#[derive(Debug, thiserror::Error)]
pub enum PresetError {
    /// The file could not be written.
    #[error("presets could not be saved: {0}")]
    Io(#[from] std::io::Error),
    /// The table could not be encoded.
    #[error("presets could not be encoded: {0}")]
    Encode(#[from] serde_json::Error),
}

impl PresetStore {
    /// A store kept only in memory (tests, and a daemon without a data directory).
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            path: None,
            table: Mutex::new(Table::new()),
            changes: tokio::sync::watch::channel(0).0,
        }
    }

    /// The store kept in `path`, read now. A missing or unreadable file starts empty: losing the
    /// presets is better than refusing to start, and the reason is logged.
    #[must_use]
    pub fn at(path: PathBuf) -> Self {
        let table = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                tracing::warn!(%error, "presets file is not readable; starting without presets");
                Table::new()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Table::new(),
            Err(error) => {
                tracing::warn!(%error, "presets file could not be read; starting without presets");
                Table::new()
            }
        };
        Self {
            path: Some(path),
            table: Mutex::new(table),
            changes: tokio::sync::watch::channel(0).0,
        }
    }

    /// The presets file that sits beside a configuration file.
    #[must_use]
    pub fn beside(config_file: &Path) -> PathBuf {
        config_file
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("presets.json")
    }

    /// A receiver that wakes on every change, for re-announcing preset buttons.
    #[must_use]
    pub fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// One appliance's presets, in the order they were saved.
    #[must_use]
    pub fn list(&self, slug: &str) -> Vec<Preset> {
        self.table.lock().get(slug).cloned().unwrap_or_default()
    }

    /// One preset by id.
    #[must_use]
    pub fn get(&self, slug: &str, id: &str) -> Option<Preset> {
        self.table
            .lock()
            .get(slug)
            .and_then(|list| list.iter().find(|preset| preset.id == id).cloned())
    }

    /// Saves a new preset and returns it. The id is derived from the name, made unique on the
    /// appliance, so a Home Assistant button keeps its entity id while the preset exists.
    ///
    /// # Errors
    ///
    /// [`PresetError`] when the file cannot be written; the preset is then not kept either.
    pub fn add(
        &self,
        slug: &str,
        name: &str,
        program: String,
        options: BTreeMap<String, String>,
    ) -> Result<Preset, PresetError> {
        let mut table = self.table.lock();
        let list = table.entry(slug.to_owned()).or_default();
        let base = id_for(name);
        // One more candidate than there are presets is always enough to find a free id.
        let id = (1..=list.len() + 1)
            .map(|n| {
                if n == 1 {
                    base.clone()
                } else {
                    format!("{base}_{n}")
                }
            })
            .find(|candidate| list.iter().all(|preset| &preset.id != candidate))
            .unwrap_or(base);
        let preset = Preset {
            id,
            name: name.trim().to_owned(),
            program,
            options,
        };
        list.push(preset.clone());
        if let Err(error) = self.persist(&table) {
            if let Some(list) = table.get_mut(slug) {
                list.pop();
            }
            return Err(error);
        }
        drop(table);
        self.changes.send_modify(|generation| *generation += 1);
        Ok(preset)
    }

    /// Removes a preset; `false` when there was none with that id.
    ///
    /// # Errors
    ///
    /// [`PresetError`] when the file cannot be written.
    pub fn remove(&self, slug: &str, id: &str) -> Result<bool, PresetError> {
        let mut table = self.table.lock();
        let Some(list) = table.get_mut(slug) else {
            return Ok(false);
        };
        let Some(at) = list.iter().position(|preset| preset.id == id) else {
            return Ok(false);
        };
        let removed = list.remove(at);
        if let Err(error) = self.persist(&table) {
            // Keep memory and disk in step: the preset stays, as it does on disk.
            if let Some(list) = table.get_mut(slug) {
                list.insert(at, removed);
            }
            return Err(error);
        }
        drop(table);
        self.changes.send_modify(|generation| *generation += 1);
        Ok(true)
    }

    /// Renames a preset and changes values of options it already holds, keeping its id, so its
    /// Home Assistant button stays the same entity. Its programme stays, and an option it does not
    /// hold is ignored: which options a programme takes comes from the appliance at save time.
    /// `None` when there is no preset with that id.
    ///
    /// # Errors
    ///
    /// [`PresetError`] when the file cannot be written; the preset then stays as it was.
    pub fn update(
        &self,
        slug: &str,
        id: &str,
        name: &str,
        options: &BTreeMap<String, String>,
    ) -> Result<Option<Preset>, PresetError> {
        let mut table = self.table.lock();
        let Some(preset) = table
            .get_mut(slug)
            .and_then(|list| list.iter_mut().find(|preset| preset.id == id))
        else {
            return Ok(None);
        };
        let before = preset.clone();
        name.trim().clone_into(&mut preset.name);
        for (key, value) in &mut preset.options {
            if let Some(changed) = options.get(key) {
                value.clone_from(changed);
            }
        }
        let updated = preset.clone();
        if let Err(error) = self.persist(&table) {
            if let Some(preset) = table
                .get_mut(slug)
                .and_then(|list| list.iter_mut().find(|preset| preset.id == id))
            {
                *preset = before;
            }
            return Err(error);
        }
        drop(table);
        self.changes.send_modify(|generation| *generation += 1);
        Ok(Some(updated))
    }

    fn persist(&self, table: &Table) -> Result<(), PresetError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let bytes = serde_json::to_vec_pretty(table)?;
        let staged = path.with_extension("json.tmp");
        std::fs::write(&staged, bytes)?;
        std::fs::rename(&staged, path)?;
        Ok(())
    }
}

/// The start-control body that runs `preset`: `{"program":…,"options":{…}}`, as the MQTT start
/// topic and `hc_core::bridge::build_start_with_options` read it.
#[must_use]
pub fn start_payload(preset: &Preset) -> String {
    serde_json::json!({ "program": preset.program, "options": preset.options }).to_string()
}

/// Whether `payload` is a request with a body (`{"program":…}`), as a preset sends it, rather than
/// a press or a bare programme key.
fn is_request(payload: &str) -> bool {
    payload.trim_start().starts_with('{')
}

/// The programme a start payload names, in any form the start topic takes: a request's `program` or
/// a bare programme key. `None` for a press, which starts the selected one, and for a request that
/// does not parse.
fn requested_program(payload: &str) -> Option<String> {
    if is_request(payload) {
        return serde_json::from_str::<serde_json::Value>(payload)
            .ok()?
            .get("program")?
            .as_str()
            .map(str::to_owned);
    }
    hc_core::bridge::named_programme(payload).map(str::to_owned)
}

/// Why an edited preset's values cannot be stored, or `None` when they can.
///
/// Only a value that changes is judged: it must be one the appliance declares for the option, and of
/// the stored value's kind, so a number field left empty is caught here rather than at the start.
#[must_use]
pub fn invalid_change(
    model: &hc_profile::EntityModel,
    preset: &Preset,
    options: &BTreeMap<String, String>,
) -> Option<String> {
    let kind = |text: &str| {
        serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .map(|value| (value.is_number(), value.is_boolean()))
            .unwrap_or_default()
    };
    preset.options.iter().find_map(|(key, stored)| {
        let value = options.get(key).filter(|value| *value != stored)?;
        // An enumeration's members are names, some of which read as numbers; the check below knows them.
        let named = model
            .entity_by_key(key)
            .is_some_and(|entity| model.enum_type_of(entity).is_some());
        if value.trim().is_empty() || (!named && kind(value) != kind(stored)) {
            return Some(format!("'{value}' is not a value for {key}"));
        }
        hc_core::bridge::check_value(model, key, value)
            .err()
            .map(|error| format!("{key}: {error}"))
    })
}

/// How long a start waits for the appliance to report the programme it was asked to select. The
/// washer takes about four seconds.
const SELECTION_WAIT: Duration = Duration::from_secs(10);
/// How often it looks.
const SELECTION_POLL: Duration = Duration::from_millis(200);
/// Once the selection shows, how long the appliance gets to report that programme's options.
const OPTIONS_SETTLE: Duration = Duration::from_millis(800);

/// Selects the programme a start request names, when the appliance has another one selected, and
/// waits for it to show.
///
/// The appliance reports access and availability for the *selected* programme's options, so
/// [`startable_payload`] can only judge a preset's options once its programme is the selected one:
/// a Max Efficient preset pressed while Intensive is selected would otherwise be judged by
/// Intensive's options. Nothing is selected on an appliance where a selection starts the programme
/// (see [`hc_core::bridge::build_select_only_command`] and [`selecting_only_selects`]), nor for a
/// payload that names no programme.
///
/// # Errors
///
/// The guard's or the appliance's refusal of the selection, or a selection that does not show where
/// the options are written to the selected programme next (see [`start_in_steps`]): they would land
/// on another one.
pub async fn select_for_start(
    state: &crate::state::AppState,
    slug: &str,
    payload: &str,
) -> Result<(), hc_core::write::WriteError> {
    let Some(program) = requested_program(payload) else {
        return Ok(());
    };
    let (Some(entry), Some(writer)) = (state.devices().entry(slug), state.writers().writer(slug))
    else {
        return Ok(());
    };
    let selected = || entry.selected_program_key(state.shadows().shadow(slug).as_deref());
    if selected().as_deref() == Some(program.as_str()) {
        return Ok(());
    }
    // A washer takes no programme while it is off: it reports the selection read-only then.
    let shadow = state.shadows().shadow(slug);
    let entities = entry.entity_descriptors(shadow.as_deref());
    if !selection_open(&entities) {
        return Err(hc_core::write::WriteError::NotNow(
            "remote start is off: switch it on at the appliance".to_owned(),
        ));
    }
    let device_type = &entry.profile.identity().device_type;
    let written_apart = starts_in_steps(device_type)
        || (selecting_only_selects(device_type) && start_held_back(&entities));
    let command = hc_core::bridge::build_select_only_command(&entry.model, &entry.live, &program)
        .or_else(|| {
            selecting_only_selects(device_type)
                .then(|| hc_core::bridge::build_select_command(&entry.model, &program).ok())
                .flatten()
        });
    let Some(command) = command else {
        return Ok(());
    };
    writer.lock().await.write(&command).await?;
    let deadline = tokio::time::Instant::now() + SELECTION_WAIT;
    while selected().as_deref() != Some(program.as_str()) {
        if tokio::time::Instant::now() >= deadline {
            if written_apart {
                return Err(hc_core::write::WriteError::NotNow(
                    "the appliance did not confirm the programme; nothing was started".to_owned(),
                ));
            }
            tracing::warn!(device = %slug, %program, "the selection did not show; starting anyway");
            return Ok(());
        }
        tokio::time::sleep(SELECTION_POLL).await;
    }
    tokio::time::sleep(OPTIONS_SETTLE).await;
    Ok(())
}

/// Whether the appliance reports it would refuse a start now for a reason a selection does not
/// share: remote start off at the appliance, or its door open.
fn start_held_back(entities: &[crate::types::EntityDescriptor]) -> bool {
    let value = |suffix: &str| {
        entities
            .iter()
            .find(|entity| {
                entity
                    .feature_key
                    .as_deref()
                    .is_some_and(|key| key.ends_with(suffix))
            })
            .and_then(|entity| entity.value.as_deref())
    };
    if value("Status.RemoteControlStartAllowed") == Some("false") {
        return true;
    }
    let door = value("Status.DoorState").map(|door| door.rsplit('.').next().unwrap_or(door));
    matches!(door, Some("Open" | "Ajar"))
}

/// How [`start_in_steps`] left a preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stepped {
    /// Selected with its options; the start is left to the appliance (remote start off, door open).
    Selected,
    /// Options written one by one, then started without options.
    Started,
}

/// Starts a preset step by step where one frame will not do, as the vendor app does: the
/// programme is selected and its options written one by one, then started without options.
///
/// Remote start off or the door open (laundry and dishwashers): only selected, so only the start at
/// the appliance is left. Otherwise a washer or dryer still gets the steps, because it answers a
/// start frame that carries options with a 400 even when each of them is writable.
///
/// Runs after [`select_for_start`]. `None` when the one-frame start is to be tried instead: always
/// for a payload that brings no options (a press, a bare programme key), so the appliance itself
/// answers whether it starts.
pub async fn start_in_steps(
    state: &crate::state::AppState,
    slug: &str,
    payload: &str,
) -> Option<Result<Stepped, hc_core::write::WriteError>> {
    if !is_request(payload) || requested_program(payload).is_none() {
        return None;
    }
    let entry = state.devices().entry(slug)?;
    let device_type = &entry.profile.identity().device_type;
    if !selecting_only_selects(device_type) {
        return None;
    }
    let shadow = state.shadows().shadow(slug);
    if start_held_back(&entry.entity_descriptors(shadow.as_deref())) {
        return Some(
            write_options(state, slug, &entry, payload)
                .await
                .map(|()| Stepped::Selected),
        );
    }
    if !starts_in_steps(device_type) {
        return None;
    }
    if let Err(error) = write_options(state, slug, &entry, payload).await {
        return Some(Err(error));
    }
    Some(
        start_plain(state, slug, payload)
            .await
            .map(|()| Stepped::Started),
    )
}

/// Starts the programme `payload` names (else the selected one) without options, through the
/// device's guarded writer.
async fn start_plain(
    state: &crate::state::AppState,
    slug: &str,
    payload: &str,
) -> Result<(), hc_core::write::WriteError> {
    let (Some(entry), Some(writer)) = (state.devices().entry(slug), state.writers().writer(slug))
    else {
        return Err(hc_core::write::WriteError::Transport(
            "no live session to the appliance".to_owned(),
        ));
    };
    let program = requested_program(payload);
    let values = state
        .shadows()
        .shadow(slug)
        .map(|shadow| shadow.lock().clone());
    let command =
        hc_core::bridge::build_start_command(&entry.model, values.as_ref(), program.as_deref())
            .map_err(|error| hc_core::write::WriteError::NotNow(error.to_string()))?;
    let command = hc_core::write::on_current_start_path(command, &entry.model, &entry.live);
    writer.lock().await.write(&command).await
}

/// Writes the options of `payload` the selected programme takes, each as its own value, skipping
/// those already set. Every option is tried; the first refusal is returned, a value the appliance
/// does not declare included: starting without it would run something else than the preset says.
async fn write_options(
    state: &crate::state::AppState,
    slug: &str,
    entry: &crate::state::DeviceEntry,
    payload: &str,
) -> Result<(), hc_core::write::WriteError> {
    let Some(writer) = state.writers().writer(slug) else {
        return Ok(());
    };
    let shadow = state.shadows().shadow(slug);
    let request = start_request(entry, shadow.as_deref(), payload);
    let Some(options) = serde_json::from_str::<serde_json::Value>(&request)
        .ok()
        .and_then(|request| request.get("options")?.as_object().cloned())
    else {
        return Ok(());
    };
    let entities = entry.entity_descriptors(shadow.as_deref());
    let mut first_refusal = None;
    for (key, value) in &options {
        let Some(value) = value.as_str() else {
            continue;
        };
        let Some(entity) = entities
            .iter()
            .find(|entity| entity.feature_key.as_deref() == Some(key.as_str()))
        else {
            continue;
        };
        if entity.value.as_deref() == Some(value) {
            continue;
        }
        let Some(topic) = entry
            .mapping
            .entries()
            .iter()
            .find(|mapped| u32::from(mapped.uid) == entity.uid)
            .and_then(|mapped| mapped.command_topic.as_deref())
        else {
            continue;
        };
        let command = match hc_core::bridge::build_write_command(
            &entry.model,
            &entry.mapping,
            topic,
            value,
        ) {
            Ok(command) => command,
            Err(error) => {
                tracing::warn!(device = %slug, option = %key, %error, "preset option not written");
                first_refusal.get_or_insert_with(|| {
                    hc_core::write::WriteError::NotNow(format!("{key}: {error}"))
                });
                continue;
            }
        };
        if let Err(error) = writer.lock().await.write(&command).await {
            tracing::warn!(device = %slug, option = %key, %error, "preset option refused");
            first_refusal.get_or_insert(error);
        }
    }
    first_refusal.map_or(Ok(()), Err)
}

/// The start request to send for `payload` on `entry`: filtered by [`startable_payload`] when the
/// programme it names is the one the appliance has selected, else unchanged.
///
/// The live access and availability words describe the *selected* programme's options. Judged
/// against another programme's (or none, on an idle washer) they would drop options the preset's
/// programme takes; the start frame's own per-programme check
/// (`hc_core::bridge::build_start_with_options`) still applies then.
#[must_use]
pub fn start_request(
    entry: &crate::state::DeviceEntry,
    shadow: Option<&parking_lot::Mutex<hc_core::shadow::Shadow>>,
    payload: &str,
) -> String {
    let named = requested_program(payload);
    match named {
        Some(program) if entry.selected_program_key(shadow).as_deref() == Some(&program) => {
            startable_payload(payload, &entry.entity_descriptors(shadow))
                .unwrap_or_else(|| payload.to_owned())
        }
        _ => payload.to_owned(),
    }
}

/// Whether the appliance takes a programme selection now, by the access it reports on
/// `Root.SelectedProgram`. A washer reports it read-only while switched off; a dishwasher keeps it
/// writable. An appliance that reports no access word is asked.
fn selection_open(entities: &[crate::types::EntityDescriptor]) -> bool {
    entities
        .iter()
        .find(|entity| {
            entity
                .feature_key
                .as_deref()
                .is_some_and(|key| key.ends_with("Root.SelectedProgram"))
        })
        .and_then(|entity| entity.access.as_deref())
        .is_none_or(|access| hc_profile::Access::parse(access).is_writable())
}

/// Whether a selection on this kind of appliance only selects, whatever its profile says.
///
/// A washer declares `<activeProgram>` read until remote start is on, like a hob, yet a programme
/// can be chosen on it (as in the vendor app) with the door open and remote start off; on a hob or
/// an oven the selection is the start. Only the kinds known to select apart are listed, so an
/// unknown appliance is never started by a selection.
fn selecting_only_selects(device_type: &str) -> bool {
    matches!(
        device_type.to_ascii_lowercase().as_str(),
        "dishwasher" | "washer" | "washingmachine" | "dryer" | "washerdryer"
    )
}

/// Whether this kind of appliance refuses a start frame that carries options, so a preset starts in
/// steps (see [`start_in_steps`]). Seen on a washer-dryer: each option and a bare start were
/// accepted, the start with the same options was refused with a 400. A dishwasher takes the frame.
fn starts_in_steps(device_type: &str) -> bool {
    matches!(
        device_type.to_ascii_lowercase().as_str(),
        "washer" | "washingmachine" | "dryer" | "washerdryer"
    )
}

/// `payload` with only the options the appliance accepts now.
///
/// Judged by `entities`, the live descriptors: available, and writable by the appliance's current
/// access word (`writable` only says the feature has a set topic). The appliance answers a start
/// that sets an option it only reports at the moment with a 400, and a preset keeps the options it
/// had when it was saved. `None` when `payload` is not a start request with options (a press, a
/// bare programme key), which then goes out unchanged.
#[must_use]
pub fn startable_payload(
    payload: &str,
    entities: &[crate::types::EntityDescriptor],
) -> Option<String> {
    let mut request: serde_json::Value = serde_json::from_str(payload).ok()?;
    let options = request.get_mut("options")?.as_object_mut()?;
    options.retain(|key, _| {
        entities
            .iter()
            .find(|entity| entity.feature_key.as_deref() == Some(key.as_str()))
            .is_some_and(|entity| {
                entity.available
                    && entity.writable
                    && entity
                        .access
                        .as_deref()
                        .is_none_or(|access| hc_profile::Access::parse(access).is_writable())
            })
    });
    Some(request.to_string())
}

/// A stable, readable id from a preset's name: lower case, ASCII letters and digits, `_` between.
fn id_for(name: &str) -> String {
    let mut id = String::new();
    for ch in name.trim().to_lowercase().chars() {
        let mapped = match ch {
            'ä' => "ae".to_owned(),
            'ö' => "oe".to_owned(),
            'ü' => "ue".to_owned(),
            'ß' => "ss".to_owned(),
            c if c.is_ascii_alphanumeric() => c.to_string(),
            _ => "_".to_owned(),
        };
        id.push_str(&mapped);
    }
    let id = id
        .split('_')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    if id.is_empty() {
        "preset".to_owned()
    } else {
        id
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PresetStore, id_for, selecting_only_selects, selection_open, start_held_back,
        startable_payload, starts_in_steps,
    };

    #[test]
    fn laundry_starts_a_preset_in_two_steps() {
        for kind in ["Washer", "WashingMachine", "Dryer", "WasherDryer"] {
            assert!(starts_in_steps(kind), "{kind} refuses a start with options");
        }
        for kind in ["Dishwasher", "Hob", "Oven", ""] {
            assert!(!starts_in_steps(kind), "{kind} keeps the one-frame start");
        }
    }

    #[test]
    fn a_switched_off_washer_takes_no_selection() {
        let off = descriptor("BSH.Common.Root.SelectedProgram", "read");
        let on = descriptor("BSH.Common.Root.SelectedProgram", "readWrite");
        assert!(!selection_open(&[off]));
        assert!(selection_open(&[on]));
        assert!(
            selection_open(&[]),
            "an appliance that says nothing is asked"
        );
    }

    fn status(key: &str, value: &str) -> crate::types::EntityDescriptor {
        let mut entity = descriptor(key, "read");
        entity.value = Some(value.to_owned());
        entity
    }

    #[test]
    fn a_start_is_held_back_by_remote_start_off_or_an_open_door() {
        let allowed = status("BSH.Common.Status.RemoteControlStartAllowed", "true");
        let off = status("BSH.Common.Status.RemoteControlStartAllowed", "false");
        let open = status(
            "BSH.Common.Status.DoorState",
            "BSH.Common.EnumType.DoorState.Open",
        );
        let closed = status("BSH.Common.Status.DoorState", "Closed");
        assert!(start_held_back(&[off, closed.clone()]));
        assert!(start_held_back(&[allowed.clone(), open]));
        assert!(!start_held_back(&[allowed, closed]));
        assert!(
            !start_held_back(&[]),
            "an appliance that reports neither is asked"
        );
    }

    #[test]
    fn only_laundry_and_dishwashers_are_selected_ahead_of_a_start() {
        for kind in ["Dishwasher", "Washer", "Dryer", "WasherDryer"] {
            assert!(selecting_only_selects(kind), "{kind} selects apart");
        }
        for kind in ["Hob", "Oven", "CookProcessor", "CoffeeMaker", ""] {
            assert!(
                !selecting_only_selects(kind),
                "{kind} could start on a selection"
            );
        }
    }

    fn descriptor(key: &str, access: &str) -> crate::types::EntityDescriptor {
        serde_json::from_value(serde_json::json!({
            "uid": 1,
            "feature_key": key,
            "access": access,
            "writable": true,
            "options": [],
            "label": key,
            "label_source": "derived",
            "option_labels": {},
            "prominent": false,
            "available": true,
        }))
        .expect("a descriptor")
    }

    #[test]
    fn a_start_keeps_only_the_options_the_appliance_accepts_now() {
        let entities = [
            descriptor("Dishcare.Dishwasher.Option.HalfLoad", "readWrite"),
            descriptor("Dishcare.Dishwasher.Option.SilenceOnDemand", "read"),
        ];
        let payload = r#"{"program":"Dishcare.Dishwasher.Program.MaxEfficient","options":{"Dishcare.Dishwasher.Option.HalfLoad":"false","Dishcare.Dishwasher.Option.SilenceOnDemand":"false","Gone.Option":"1"}}"#;
        let started: serde_json::Value =
            serde_json::from_str(&startable_payload(payload, &entities).expect("a start request"))
                .expect("JSON");
        let options = started
            .get("options")
            .and_then(serde_json::Value::as_object)
            .expect("options");
        assert_eq!(
            options.keys().collect::<Vec<_>>(),
            ["Dishcare.Dishwasher.Option.HalfLoad"],
            "an option the appliance only reports now, or no longer has, stays home"
        );
        assert_eq!(
            started.get("program").and_then(serde_json::Value::as_str),
            Some("Dishcare.Dishwasher.Program.MaxEfficient")
        );
        assert_eq!(
            startable_payload("PRESS", &entities),
            None,
            "a press goes out unchanged"
        );
    }

    #[test]
    fn ids_come_from_the_name_and_stay_unique() {
        assert_eq!(id_for("Handtücher 60°"), "handtuecher_60");
        assert_eq!(id_for("  "), "preset");
        let store = PresetStore::in_memory();
        let first = store
            .add(
                "washer",
                "Towels",
                "P".to_owned(),
                std::collections::BTreeMap::default(),
            )
            .expect("saved");
        let second = store
            .add(
                "washer",
                "Towels",
                "P".to_owned(),
                std::collections::BTreeMap::default(),
            )
            .expect("saved");
        assert_eq!(first.id, "towels");
        assert_eq!(second.id, "towels_2");
        assert_eq!(store.list("washer").len(), 2);
        assert!(store.remove("washer", "towels").expect("removed"));
        assert!(!store.remove("washer", "towels").expect("already gone"));
        assert_eq!(store.list("washer").len(), 1);
    }

    #[test]
    fn a_change_wakes_the_watchers() {
        let store = PresetStore::in_memory();
        let changes = store.changes();
        store
            .add(
                "dishwasher",
                "Eco",
                "P".to_owned(),
                std::collections::BTreeMap::default(),
            )
            .expect("saved");
        assert!(changes.has_changed().expect("sender alive"));
    }

    #[test]
    fn an_update_keeps_the_id_and_the_programme() {
        let store = PresetStore::in_memory();
        let options = std::collections::BTreeMap::from([
            ("Temp".to_owned(), "40".to_owned()),
            ("Spin".to_owned(), "1400".to_owned()),
        ]);
        store
            .add("washer", "Towels", "P".to_owned(), options)
            .expect("saved");
        let changes = store.changes();
        let wanted = std::collections::BTreeMap::from([
            ("Temp".to_owned(), "60".to_owned()),
            ("Unknown".to_owned(), "x".to_owned()),
        ]);
        let updated = store
            .update("washer", "towels", " Big towels ", &wanted)
            .expect("written")
            .expect("found");
        assert_eq!(
            updated.id, "towels",
            "the Home Assistant button keeps its id"
        );
        assert_eq!(updated.name, "Big towels");
        assert_eq!(updated.program, "P");
        assert_eq!(updated.options.get("Temp").map(String::as_str), Some("60"));
        assert_eq!(
            updated.options.get("Spin").map(String::as_str),
            Some("1400")
        );
        assert!(
            !updated.options.contains_key("Unknown"),
            "no option is added"
        );
        assert_eq!(store.list("washer"), vec![updated]);
        assert!(changes.has_changed().expect("sender alive"));
        assert!(
            store
                .update("washer", "nope", "X", &wanted)
                .expect("written")
                .is_none()
        );
    }
}
