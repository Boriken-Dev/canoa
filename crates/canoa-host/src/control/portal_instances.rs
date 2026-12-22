//! `portal/instances`, `portal/stop`, `portal/remove`, `portal/settings` and `portal/settings_set`: the people's hosts the portal's
//! instance controller runs, and the settings that name it, for the Portal page of Settings. They are the administrator's, held
//! by `portal` alone: what the `canoa portal instances` and `canoa portal config` commands do, over the control channel.
//!
//! The portal reads `[portal]` from the system's canoa.cfg (and the installed one), never the account's own, so these methods read
//! and write those files and never this host's own table. A host that serves a person of a portal answers none of them.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the control channel is std's"
)]

#[cfg(not(all(unix, feature = "portal")))]
mod absent {
    use serde_json::Value;

    use super::super::params::Refusal;
    use super::super::{Caller, Control, REFUSED};

    impl Control {
        /// This build has no portal.
        // typed-boundary: free-form a control method's parameters and answer are the JSON-RPC envelope
        pub(in super::super) fn r_portal(
            &self,
            _: &Caller,
            _: &str,
            _: &Value,
        ) -> Result<Value, Refusal> {
            Err((REFUSED, "this host runs no portal".to_owned()))
        }
    }
}

#[cfg(all(unix, feature = "portal"))]
mod live {
    use std::collections::BTreeSet;

    use canoa::config_store::{Changes, ConfigStore as _, Op, value_of};
    use canoa::instance_controller::{
        Activity, InstanceController, Listed, RemoveStorage, State, StatusOf, Stop, Storage,
    };
    use coqui_acp_api::guatiao::Status as Code;
    use coqui_acp_api::guatiao::library::ProviderError;
    use serde_json::{Map, Value};

    use super::super::params::{Refusal, read, reply};
    use super::super::portal_rows::{
        ControllerRow, FormRow, Held, InstanceRow, InstancesAnswer, InstancesForm, KindRow,
        LimitsRow, NameParams, PortalForm, Removed, Saved, SetParams, SettingsAnswer, Stopped,
    };
    use super::super::{Caller, Control, NOT_FOUND, REFUSED, allow, grants::Grant};
    use crate::forms::Doc;
    use crate::portal::admin::Files;
    use crate::portal::{Settings, build_controller, controller_kinds};
    use crate::portal_link::introduction::{IntroductionAnswer, IntroductionRequest};

    fn refuse(why: impl Into<String>) -> Refusal {
        (REFUSED, why.into())
    }

    fn failed(error: &ProviderError) -> Refusal {
        if error.status == Code::GUATIAO_ERR_NOT_FOUND {
            (NOT_FOUND, error.message().to_owned())
        } else {
            refuse(error.message().to_owned())
        }
    }

    /// The state's word, and how an ended instance ended.
    fn state_words(state: &State) -> (&'static str, Option<i32>) {
        match state {
            State::Absent => ("absent", None),
            State::Starting => ("starting", None),
            State::Running => ("running", None),
            State::Stopping => ("stopping", None),
            State::Exited { code } => ("exited", *code),
            State::Failed => ("failed", None),
            _ => ("unknown", None),
        }
    }

    fn storage_word(storage: Storage) -> &'static str {
        match storage {
            Storage::Persistent => "persistent",
            Storage::Instance => "instance",
            _ => "other",
        }
    }

    /// What the host of a running instance says it is doing, from the controller or, failing that, the host itself.
    fn activity_of(controller: &dyn InstanceController, each: &Listed) -> Option<Activity> {
        let status = controller
            .status(
                StatusOf::of(&each.person_key, &each.name, each.slot),
                &crate::reach::host(),
            )
            .ok()?;
        status.activity.or_else(|| {
            let link = status.link?;
            match crate::portal::ask_link(
                &link,
                status.secret.as_ref(),
                &IntroductionRequest::Activity,
            ) {
                Ok(IntroductionAnswer::Activity { activity }) => Some(activity),
                _ => None,
            }
        })
    }

    fn row_of(controller: &dyn InstanceController, each: &Listed) -> InstanceRow {
        let (state, exit_code) = state_words(&each.state);
        let running = each.state == State::Running;
        let status = controller
            .status(
                StatusOf::of(&each.person_key, &each.name, each.slot),
                &crate::reach::host(),
            )
            .ok();
        let activity = if running {
            activity_of(controller, each)
        } else {
            None
        };
        InstanceRow {
            person: each.person_key.clone(),
            name: each.name.clone(),
            slot: each.slot,
            state: state.to_owned(),
            exit_code,
            storage: each.storage.exists,
            storage_bytes: each.storage.bytes,
            busy: activity.as_ref().map(|activity| activity.busy),
            idle_seconds: activity.as_ref().map(|activity| activity.idle_ms / 1000),
            holds: activity
                .map(|activity| {
                    activity
                        .reasons
                        .into_iter()
                        .map(|reason| Held {
                            kind: reason.kind,
                            count: reason.count,
                            detail: reason.detail,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            since: status.as_ref().and_then(|status| status.since_unix),
            detail: status.and_then(|status| status.detail),
        }
    }

    impl Control {
        /// The files the portal's settings are read from and written to.
        fn portal_files(&self) -> Result<Files, Refusal> {
            #[cfg(test)]
            if let Some(files) = &self.portal_files {
                return Ok(files.clone());
            }
            Files::resolve(None).map_err(refuse)
        }

        /// The portal's settings as the files say them, or why they are not usable.
        fn portal_settings_of(files: &Files) -> Result<Settings, Refusal> {
            let table = guatiao::Value::from(files.table().map_err(refuse)?);
            Settings::from_value(&table).map_err(|why| refuse(format!("[portal] {why}")))
        }

        /// The instance of `name`, among those the controller lists.
        fn instance_of(controller: &dyn InstanceController, name: &str) -> Result<Listed, Refusal> {
            controller
                .list(&crate::reach::host())
                .map_err(|error| failed(&error))?
                .into_iter()
                .find(|each| each.name == name)
                .ok_or_else(|| (NOT_FOUND, format!("{name} has no instance")))
        }

        fn instances(&self) -> Result<InstancesAnswer, Refusal> {
            let files = self.portal_files()?;
            let configured = files.configured().map_err(refuse)?;
            let mut answer = InstancesAnswer {
                configured,
                controller: None,
                limits: LimitsRow {
                    cpu_millis: 0,
                    memory_bytes: 0,
                    pids: 0,
                },
                instances: Vec::new(),
                problem: None,
            };
            if !configured {
                return Ok(answer);
            }
            let settings = match Self::portal_settings_of(&files) {
                Ok(settings) => settings,
                Err((_, why)) => {
                    answer.problem = Some(why);
                    return Ok(answer);
                }
            };
            answer.limits = LimitsRow {
                cpu_millis: settings.instances.cpu_millis,
                memory_bytes: settings.instances.memory_bytes,
                pids: settings.instances.pids,
            };
            let controller = match build_controller(&settings) {
                Ok(controller) => controller,
                Err(why) => {
                    answer.problem = Some(why);
                    return Ok(answer);
                }
            };
            if let Ok(info) = controller.describe() {
                answer.controller = Some(ControllerRow {
                    id: settings.instances.controller.clone(),
                    title: info.title,
                    detail: info.detail,
                    storage: info
                        .storage
                        .into_iter()
                        .map(|each| storage_word(each).to_owned())
                        .collect(),
                    links: info
                        .links
                        .into_iter()
                        .map(|each| format!("{each:?}").to_lowercase())
                        .collect(),
                });
            }
            match controller.list(&crate::reach::host()) {
                Ok(listed) => {
                    answer.instances = listed
                        .iter()
                        .map(|each| row_of(controller.as_ref(), each))
                        .collect();
                }
                Err(error) => answer.problem = Some(error.message().to_owned()),
            }
            Ok(answer)
        }

        fn stop_instance(&self, name: &str) -> Result<(), Refusal> {
            let files = self.portal_files()?;
            let settings = Self::portal_settings_of(&files)?;
            let controller = build_controller(&settings).map_err(refuse)?;
            let found = Self::instance_of(controller.as_ref(), name)?;
            controller
                .stop(
                    Stop::of(&found.person_key, &found.name, found.slot),
                    &crate::reach::host(),
                )
                .map_err(|error| failed(&error))
        }

        /// Ends the instance of `name` if one is up, then deletes the person's storage.
        fn remove_instance(&self, name: &str) -> Result<bool, Refusal> {
            let files = self.portal_files()?;
            let settings = Self::portal_settings_of(&files)?;
            let controller = build_controller(&settings).map_err(refuse)?;
            let found = Self::instance_of(controller.as_ref(), name)?;
            if found.state != State::Absent {
                controller
                    .stop(
                        Stop::of(&found.person_key, &found.name, found.slot),
                        &crate::reach::host(),
                    )
                    .map_err(|error| failed(&error))?;
            }
            match controller.remove_storage(
                RemoveStorage::of(&found.person_key, &found.name, found.slot),
                &crate::reach::host(),
            ) {
                Ok(()) => Ok(true),
                // Nothing of the person's is kept: the instance is gone, which is what was asked.
                Err(error) if error.status == Code::GUATIAO_ERR_NOT_FOUND => Ok(false),
                Err(error) => Err(failed(&error)),
            }
        }

        fn settings_answer(&self) -> Result<SettingsAnswer, Refusal> {
            let files = self.portal_files()?;
            let configured = files.configured().map_err(refuse)?;
            let table = guatiao::Value::from(files.table().map_err(refuse)?);
            let whole = canoa::config_store::json_of(&table)
                .ok_or_else(|| refuse("[portal] holds a value JSON cannot"))?;
            let instances = member_of(&whole, "instances");
            let (problem, settings) = match Settings::from_value(&table) {
                Ok(settings) => (None, Some(settings)),
                Err(why) => (Some(format!("[portal] {why}")), None),
            };
            let fallback = Settings::default();
            let kinds = controller_kinds(settings.as_ref().unwrap_or(&fallback)).map_err(refuse)?;
            let chosen = form_from::<InstancesForm>(&instances)
                .unwrap_or_else(|| InstancesForm::new("system"));
            Ok(SettingsAnswer {
                configured,
                file: files.write.display().to_string(),
                portal: FormRow {
                    schema: Doc::of::<PortalForm>().map_err(refuse)?,
                    values: form_from::<PortalForm>(&whole).unwrap_or_default(),
                },
                instances: FormRow {
                    schema: Doc::of::<InstancesForm>().map_err(refuse)?,
                    values: chosen,
                },
                controllers: kinds
                    .into_iter()
                    .map(|kind| KindRow {
                        id: kind.id,
                        schema: kind.schema,
                    })
                    .collect(),
                settings: member_of(&instances, "settings")
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                problem,
            })
        }

        fn save_settings(&self, change: SetParams) -> Result<Saved, Refusal> {
            let files = self.portal_files()?;
            let table = guatiao::Value::from(files.table().map_err(refuse)?);
            let mut after = canoa::config_store::json_of(&table)
                .ok_or_else(|| refuse("[portal] holds a value JSON cannot"))?;
            let mut ops: Vec<(Vec<String>, Option<Value>)> = Vec::new();
            if let Some(form) = &change.portal {
                form_ops(&["portal"], form, &mut ops)?;
            }
            if let Some(form) = &change.instances {
                form_ops(&["portal", "instances"], form, &mut ops)?;
            }
            if let Some(settings) = &change.settings {
                let object: Map<String, Value> = settings
                    .iter()
                    .map(|(key, value)| {
                        crate::forms::json_of(value)
                            .map(|json| (key.clone(), json))
                            .map_err(refuse)
                    })
                    .collect::<Result<_, _>>()?;
                let path = ["portal", "instances", "settings"]
                    .map(str::to_owned)
                    .to_vec();
                ops.push((path, (!object.is_empty()).then_some(Value::Object(object))));
            }
            for (path, value) in &ops {
                apply(&mut after, &path[1..], value.clone());
            }
            let checked = crate::format::unset(&value_of(&after))
                .ok_or_else(|| refuse("the portal's settings are not a table"))?;
            let settings = Settings::from_value(&checked)
                .map_err(|why| (super::super::BAD_PARAMS, format!("not taken: {why}")))?;
            build_controller(&settings)
                .map_err(|why| (super::super::BAD_PARAMS, format!("not taken: {why}")))?;
            let changes: Vec<Op> = ops
                .iter()
                .map(|(path, value)| {
                    let keys = path.iter().map(String::as_str);
                    match value {
                        Some(json) => Op::set(keys, value_of(json)),
                        None => Op::remove(keys),
                    }
                })
                .collect();
            crate::config_store::FileStore::at(&files.write)
                .change(Changes::of(changes), &crate::reach::host())
                .map_err(|error| refuse(format!("{}: {error}", files.write.display())))?;
            Ok(Saved {
                saved: true,
                file: files.write.display().to_string(),
                restart: true,
            })
        }

        /// The methods of `portal/*`.
        // typed-boundary: free-form a control method's parameters and answer are the JSON-RPC envelope, read into a struct first
        pub(in super::super) fn r_portal(
            &self,
            caller: &Caller,
            method: &str,
            params: &Value,
        ) -> Result<Value, Refusal> {
            allow(caller, Grant::Portal)?;
            if self
                .accounts
                .as_ref()
                .is_some_and(super::super::accounts::Accounts::portal)
            {
                return Err((
                    super::super::DENIED,
                    "this host serves a person of a portal, and only the portal's administrator manages the portal".to_owned(),
                ));
            }
            match method {
                "portal/instances" => self.instances().map(|answer| reply(&answer)),
                "portal/stop" => {
                    let NameParams { name } = read(method, params)?;
                    self.stop_instance(&name)?;
                    Ok(reply(&Stopped { stopped: name }))
                }
                "portal/remove" => {
                    let NameParams { name } = read(method, params)?;
                    let storage = self.remove_instance(&name)?;
                    Ok(reply(&Removed {
                        removed: name,
                        storage,
                    }))
                }
                "portal/settings" => self.settings_answer().map(|answer| reply(&answer)),
                _ => {
                    let change: SetParams = read(method, params)?;
                    self.save_settings(change).map(|answer| reply(&answer))
                }
            }
        }

        /// Reads the portal's files from `files`, not from where the system keeps them.
        #[cfg(test)]
        pub(crate) fn with_portal_files(mut self, files: Files) -> Self {
            self.portal_files = Some(files);
            self
        }
    }

    impl InstancesForm {
        /// The form of a controller called `controller` with every other key at its default.
        pub(in super::super) fn new(controller: &str) -> Self {
            Self {
                controller: controller.to_owned(),
                library: None,
                storage: None,
                storage_bytes: None,
                map: None,
                rights: None,
                cpu_millis: None,
                memory_bytes: None,
                pids: None,
            }
        }
    }

    /// The member `key` of a JSON object, null when it has none.
    // typed-boundary: free-form a table of canoa.cfg is read as the form it belongs to
    fn member_of(object: &Value, key: &str) -> Value {
        object
            .as_object()
            .and_then(|map| map.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// The form `T` the keys of `object` it declares make, none when they do not fit.
    // typed-boundary: free-form a table of canoa.cfg is read as the form it belongs to
    fn form_from<T: serde::de::DeserializeOwned + coqui_acp_api::guatiao::Schema>(
        object: &Value,
    ) -> Option<T> {
        let known: BTreeSet<String> = Doc::of::<T>().ok()?.members();
        let picked: Map<String, Value> = object
            .as_object()?
            .iter()
            .filter(|(key, _)| known.contains(*key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        serde_json::from_value::<T>(Value::Object(picked)).ok()
    }

    /// The change that makes the file hold `form` under `parent`: each key it has is set, each it declares and lacks is taken out.
    // typed-boundary: free-form a table of canoa.cfg is written from the form it belongs to
    fn form_ops<T: serde::Serialize + coqui_acp_api::guatiao::Schema>(
        parent: &[&str],
        form: &T,
        ops: &mut Vec<(Vec<String>, Option<Value>)>,
    ) -> Result<(), Refusal> {
        let held = serde_json::to_value(form).map_err(|error| refuse(error.to_string()))?;
        let held = held.as_object().cloned().unwrap_or_default();
        for key in Doc::of::<T>().map_err(refuse)?.members() {
            let mut path: Vec<String> = parent.iter().map(|word| (*word).to_owned()).collect();
            path.push(key.clone());
            ops.push((path, held.get(&key).cloned()));
        }
        Ok(())
    }

    /// Puts `value` at `path` below the table `root` (a path that starts below `[portal]`'s own table is `root`'s), taking the
    /// member out for `None` and the tables it leaves empty with it.
    // typed-boundary: free-form a table of canoa.cfg is changed before the portal's settings read it whole
    fn apply(root: &mut Value, path: &[String], value: Option<Value>) {
        let Some((first, rest)) = path.split_first() else {
            return;
        };
        let Some(table) = root.as_object_mut() else {
            return;
        };
        if rest.is_empty() {
            match value {
                Some(value) => {
                    table.insert(first.clone(), value);
                }
                None => {
                    table.remove(first);
                }
            }
            return;
        }
        let inner = table
            .entry(first.clone())
            .or_insert_with(|| Value::Object(Map::new()));
        if !inner.is_object() {
            *inner = Value::Object(Map::new());
        }
        apply(inner, rest, value);
    }
}
