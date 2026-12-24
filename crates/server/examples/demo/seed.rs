//! The demo's story: three PCs, their games, and something of everything the web UI shows.

use chrono::{DateTime, Duration, Utc};
use spielstand_protocol::paths;

use crate::{
    PIXEL_QUEST, ZELDA, ZELDA_NAME,
    client::{Demo, Device},
    reports, versions,
};

struct Pcs {
    living: Device,
    deck: Device,
    office: Device,
}

fn h(hours: i64) -> DateTime<Utc> {
    Utc::now() - Duration::hours(hours)
}

impl Demo {
    pub async fn seed(&self) -> anyhow::Result<Vec<impl Sized + use<>>> {
        // The Wohnzimmer's agent is older and can be updated from the web UI; the Arbeitszimmer's
        // is older still and needs the update command.
        let pcs = Pcs {
            living: self.pair("Wohnzimmer-PC", "bazzite", "0.1.2").await?,
            deck: self
                .pair("Steam Deck", "steamos", env!("CARGO_PKG_VERSION"))
                .await?,
            office: self.pair("Arbeitszimmer", "fedora", "0.1.0").await?,
        };
        self.elden_ring(&pcs).await?;
        self.hades(&pcs).await?;
        self.stardew_valley(&pcs).await?;
        self.hollow_knight(&pcs).await?;
        self.baldurs_gate(&pcs).await?;
        self.settings_and_reports(&pcs).await?;
        self.zelda(&pcs).await?;
        self.custom_games(&pcs).await?;

        // Wohnzimmer and Steam Deck stay connected; the Arbeitszimmer is switched off.
        Ok(vec![
            self.connect(&pcs.living).await?,
            self.connect(&pcs.deck).await?,
        ])
    }

    /// Elden Ring: a long history, its first version removed, the Steam Deck is one version behind.
    async fn elden_ring(&self, pcs: &Pcs) -> anyhow::Result<()> {
        let Pcs { living, deck, .. } = pcs;
        let mut parent = None;
        for (i, (device, at, minutes)) in [
            (living, h(24 * 40), 25),
            (living, h(170), 95),
            (deck, h(120), 40),
            (living, h(50), 180),
            (living, h(3), 72),
        ]
        .iter()
        .enumerate()
        {
            let id = self
                .upload(
                    device,
                    "ELDEN RING",
                    &format!("er-{i}"),
                    parent.as_deref(),
                    *at,
                    *minutes,
                )
                .await?;
            if i == 3 {
                self.base(deck, "ELDEN RING", &id).await?;
            }
            parent = Some(id);
        }
        self.base(living, "ELDEN RING", parent.as_deref().unwrap_or_default())
            .await?;
        Ok(())
    }

    /// Hades II: running on the Steam Deck right now.
    async fn hades(&self, pcs: &Pcs) -> anyhow::Result<()> {
        let Pcs { living, deck, .. } = pcs;
        let hades = self
            .upload(living, "Hades II", "hades-0", None, h(26), 55)
            .await?;
        self.base(deck, "Hades II", &hades).await?;
        self.presence(deck, Some("Hades II")).await?;
        Ok(())
    }

    /// Stardew Valley: played on two PCs without a sync in between, each on its own farm (the
    /// game keeps one folder per farm), so both can be kept.
    async fn stardew_valley(&self, pcs: &Pcs) -> anyhow::Result<()> {
        let Pcs { living, office, .. } = pcs;
        let farm = self
            .upload_files(
                office,
                "Stardew Valley",
                versions::stardew("spring 3", "spring 1"),
                None,
                h(80),
                30,
            )
            .await?;
        self.base(living, "Stardew Valley", &farm).await?;
        self.upload_files(
            office,
            "Stardew Valley",
            versions::stardew("summer 12", "spring 1"),
            Some(&farm),
            h(6),
            45,
        )
        .await?;
        self.upload_files(
            living,
            "Stardew Valley",
            versions::stardew("spring 3", "spring 28"),
            Some(&farm),
            h(2),
            65,
        )
        .await?;
        Ok(())
    }

    /// Two games everyone agrees on.
    async fn hollow_knight(&self, pcs: &Pcs) -> anyhow::Result<()> {
        let Pcs { living, deck, office } = pcs;
        let hk = self
            .upload(office, "Hollow Knight", "hk-0", None, h(300), 120)
            .await?;
        for d in [living, deck] {
            self.base(d, "Hollow Knight", &hk).await?;
        }
        Ok(())
    }

    /// Baldur's Gate 3: the Arbeitszimmer played on, then another program put the older
    /// state from the Wohnzimmer back over it.
    async fn baldurs_gate(&self, pcs: &Pcs) -> anyhow::Result<()> {
        let Pcs { living, office, .. } = pcs;
        let bg = self
            .upload(living, "Baldur's Gate 3", "bg3-0", None, h(30), 210)
            .await?;
        self.base(office, "Baldur's Gate 3", &bg).await?;
        let newer = self
            .upload(office, "Baldur's Gate 3", "bg3-office", Some(&bg), h(20), 150)
            .await?;
        self.agent_post(
            office,
            paths::OVERWRITES,
            serde_json::json!({ "game": "Baldur's Gate 3", "lost": newer, "found": bg }),
        )
        .await?;
        self.base(office, "Baldur's Gate 3", &bg).await?;
        Ok(())
    }

    /// Hollow Knight only backed up; game folders and what each device found.
    async fn settings_and_reports(&self, pcs: &Pcs) -> anyhow::Result<()> {
        let Pcs { living, deck, office } = pcs;
        self.admin_put(
            "/api/games/Hollow%20Knight/mode",
            serde_json::json!({ "mode": "backup" }),
        )
        .await?;
        for (device, folders, report) in [
            (living, vec!["~/Games"], reports::living_room()),
            (
                deck,
                vec!["~/Games", "/run/media/deck/SD/Games"],
                reports::steam_deck(),
            ),
            (office, vec![], reports::office()),
        ] {
            self.admin_put(
                &format!("/api/devices/{}/settings", device.id),
                serde_json::json!({ "gameFolders": folders }),
            )
            .await?;
            self.agent_post(device, paths::REPORT, report).await?;
        }
        Ok(())
    }

    /// A Switch game from Eden in the Wohnzimmer; the deck's Ryujinx has not started it yet.
    async fn zelda(&self, pcs: &Pcs) -> anyhow::Result<()> {
        let Pcs { living, .. } = pcs;
        let zelda = self
            .upload_switch(living, ZELDA_NAME, "zelda-0", h(10), 95)
            .await?;
        self.base(living, ZELDA, &zelda).await?;
        Ok(())
    }

    /// Custom games: the Steam Deck proposed one (only backed up there until it is taken
    /// over), and one adds a place to a known game on every PC.
    async fn custom_games(&self, pcs: &Pcs) -> anyhow::Result<()> {
        let Pcs { deck, .. } = pcs;
        self.agent_post(
            deck,
            paths::CUSTOM_GAMES,
            serde_json::json!({ "name": PIXEL_QUEST, "files": ["<xdgData>/PixelQuest/saves"] }),
        )
        .await?;
        let pixel = self.upload(deck, PIXEL_QUEST, "pixel-0", None, h(4), 25).await?;
        self.base(deck, PIXEL_QUEST, &pixel).await?;
        self.admin_put(
            "/api/custom-games",
            serde_json::json!({ "name": "Hades II", "files": ["<home>/Games/Hades II/saves"], "extend": true }),
        )
        .await?;
        self.agent_post(deck, paths::REPORT, reports::steam_deck())
            .await?;
        Ok(())
    }
}
