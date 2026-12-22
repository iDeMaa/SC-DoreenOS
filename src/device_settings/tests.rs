use super::*;
use doreenos_core::protocol::ChecklistCount;

fn ctx(dir: &std::path::Path) -> (Ctx, mpsc::UnboundedReceiver<HostRequest>) {
    let (_, update) = watch::channel(UpdateCheck::Off);
    let (host, requests) = mpsc::unbounded_channel();
    let ctx = Ctx {
        dir: dir.to_owned(),
        journal_dir: dir.join("test"),
        host,
        update,
        checklists: ChecklistStore::new(dir).0,
    };
    (ctx, requests)
}

#[test]
fn read_sends_only_what_a_device_may_change() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, _) = ctx(dir.path());
    let (reply, after) = answer(&ctx, &SettingsAsk::Read);
    assert!(reply.ok);
    assert_eq!(after, None);
    let state = reply.state.unwrap();
    assert_eq!(
        state,
        PcSettings {
            log_days: 0,
            safe_return: 40,
            update: UpdateCheck::Off,
            checklists: ChecklistCount {
                edited: 0,
                total: 9
            },
        }
    );
}

#[test]
fn the_newest_update_state_goes_along() {
    let dir = tempfile::tempdir().unwrap();
    let (mut ctx, _) = ctx(dir.path());
    let (said, update) = watch::channel(UpdateCheck::On);
    ctx.update = update;
    let found = UpdateCheck::Available {
        version: "0.3.1".into(),
    };
    said.send_replace(found.clone());

    let (reply, _) = answer(&ctx, &SettingsAsk::Read);

    assert_eq!(reply.state.unwrap().update, found);
}

#[test]
fn log_days_and_safe_return_are_saved_in_the_settings_file() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, _) = ctx(dir.path());
    let (reply, after) = answer(&ctx, &SettingsAsk::SetLogDays { days: 30 });
    assert_eq!(after, Some(HostRequest::Restart));
    assert_eq!(reply.state.unwrap().log_days, 30);
    let (low, _) = answer(&ctx, &SettingsAsk::SetSafeReturn { percent: 5 });
    assert!(!low.ok);
    let (reply, _) = answer(&ctx, &SettingsAsk::SetSafeReturn { percent: 35 });
    assert_eq!(reply.state.unwrap().safe_return, 35);
    let saved = Settings::load_or_create(dir.path()).unwrap();
    assert_eq!((saved.log_days, saved.safe_return), (30, 35));
}

#[test]
fn clearing_the_log_leaves_a_marker_for_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let (ctx, _) = ctx(dir.path());
    let (reply, after) = answer(&ctx, &SettingsAsk::ClearLog);
    assert!(reply.ok);
    assert_eq!(after, Some(HostRequest::Restart));
    assert!(dir.path().join("test").join(CLEAR_MARKER).exists());
}
