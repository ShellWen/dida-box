use std::time::Duration;

use futures_util::StreamExt;
use tokio::sync::watch;
use zbus::{Connection, Proxy, zvariant::OwnedValue};

use crate::config::Theme;

const APPEARANCE: &str = "org.freedesktop.appearance";
const SCHEME: &str = "color-scheme";

impl Theme {
    pub async fn light_mode(self, connection: &Connection) -> watch::Receiver<bool> {
        if self == Self::System {
            match desktop(connection).await {
                Ok(light) => return light,
                Err(error) => eprintln!("desktop theme unavailable: {error}"),
            }
        }
        watch::channel(self == Self::Light).1
    }
}

fn prefers_light(value: OwnedValue) -> bool {
    matches!(u32::try_from(value), Ok(2))
}

async fn read(portal: &Proxy<'_>) -> bool {
    let request = portal.call::<_, _, OwnedValue>("ReadOne", &(APPEARANCE, SCHEME));
    match tokio::time::timeout(Duration::from_secs(2), request).await {
        Ok(Ok(value)) => prefers_light(value),
        _ => false,
    }
}

async fn desktop(connection: &Connection) -> zbus::Result<watch::Receiver<bool>> {
    let portal = Proxy::new(
        connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .await?;
    let mut changes = portal
        .receive_signal_with_args("SettingChanged", &[(0, APPEARANCE), (1, SCHEME)])
        .await?;
    let mut owners = portal.receive_owner_changed().await?;
    let (light, current) = watch::channel(read(&portal).await);
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = light.closed() => break,
                event = changes.next() => {
                    let Some(event) = event else { break };
                    if let Ok((_, _, value)) = event.body().deserialize::<(&str, &str, OwnedValue)>() {
                        light.send_replace(prefers_light(value));
                    }
                }
                owner = owners.next() => {
                    let Some(owner) = owner else { break };
                    light.send_replace(owner.is_some() && read(&portal).await);
                }
            }
        }
    });
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    #[test]
    fn legacy_settings_follow_desktop_and_accept_overrides() {
        let initial: Settings = serde_json::from_str(r#"{"version":1}"#).unwrap();
        let light = initial.with_setting("theme", r#""light""#).unwrap();
        let dark = initial.with_setting("theme", r#""dark""#).unwrap();
        let restored = dark.with_setting("theme", r#""system""#).unwrap();
        assert!(initial.with_setting("theme", r#""invalid""#).is_err());
        assert_eq!(initial.theme, Theme::System);
        assert_eq!(restored.theme, Theme::System);
        assert_eq!(light.theme, Theme::Light);
        assert_eq!(dark.theme, Theme::Dark);
    }

    #[test]
    fn only_explicit_light_preference_overrides_dark_fallback() {
        assert!(prefers_light(2u32.into()));
        for value in [0u32, 1, 3] {
            assert!(!prefers_light(value.into()));
        }
    }
}
