// SPDX-License-Identifier: GPL-3.0-only

//! Preferências salvas localmente pelo cosmic-config
//! (~/.config/cosmic/<APP_ID>/v1/). Nenhuma conta é necessária.

use cosmic::cosmic_config::{self, CosmicConfigEntry, cosmic_config_derive::CosmicConfigEntry};

use crate::model::{Match, TeamInfo};

#[derive(Debug, Clone, CosmicConfigEntry, PartialEq, Eq)]
#[version = 1]
pub struct Config {
    /// Meus Times (favoritos), na ordem em que foram adicionados.
    pub teams: Vec<TeamInfo>,
    /// Slugs das competições acompanhadas.
    pub leagues: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            teams: Vec::new(),
            leagues: vec!["bra.1".into()],
        }
    }
}

impl Config {
    /// O jogo envolve algum dos Meus Times?
    pub fn is_fav(&self, m: &Match) -> bool {
        self.teams.iter().any(|t| m.involves(&t.id))
    }

    pub fn is_fav_team(&self, team_id: &str) -> bool {
        self.teams.iter().any(|t| t.id == team_id)
    }

    pub fn is_empty(&self) -> bool {
        self.teams.is_empty() && self.leagues.is_empty()
    }
}
