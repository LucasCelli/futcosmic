// SPDX-License-Identifier: GPL-3.0-only

//! Modelo de partidas, cache local em JSON e regras de exibição.

use std::path::PathBuf;

use chrono::{DateTime, Datelike, Duration, Local, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Team {
    pub id: String,
    pub abbr: String,
    pub name: String,
}

/// Time da lista de busca, com a liga onde foi encontrado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamInfo {
    pub id: String,
    pub abbr: String,
    pub name: String,
    pub league_slug: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchState {
    Scheduled,
    Live,
    HalfTime,
    Finished,
    Postponed,
    Canceled,
    Suspended,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Match {
    pub id: String,
    pub league_slug: String,
    pub league: String,
    pub home: Team,
    pub away: Team,
    pub start: DateTime<Utc>,
    /// `false` quando a fonte ainda não confirmou o horário.
    pub time_valid: bool,
    pub state: MatchState,
    pub clock: Option<String>,
    pub detail: Option<String>,
    pub home_score: Option<u32>,
    pub away_score: Option<u32>,
}

impl Match {
    pub fn is_live(&self) -> bool {
        matches!(self.state, MatchState::Live | MatchState::HalfTime)
    }

    pub fn involves(&self, team_id: &str) -> bool {
        self.home.id == team_id || self.away.id == team_id
    }

    /// "FLA 2–1 PAL" ou "FLA × PAL" quando não há placar.
    pub fn scoreline(&self) -> String {
        match (self.home_score, self.away_score) {
            (Some(h), Some(a)) => format!("{} {h}–{a} {}", self.home.abbr, self.away.abbr),
            _ => format!("{} × {}", self.home.abbr, self.away.abbr),
        }
    }

    /// Minuto ou estado curto da partida em andamento.
    pub fn live_label(&self) -> String {
        if self.state == MatchState::HalfTime {
            return "Intervalo".into();
        }
        match &self.clock {
            Some(c) => c.replace('\'', "′"),
            None => "Ao vivo".into(),
        }
    }

    /// Texto de situação usado no pop-up.
    pub fn status_label(&self) -> String {
        match self.state {
            MatchState::Live | MatchState::HalfTime => self.live_label(),
            MatchState::Finished => match self.detail.as_deref() {
                Some("AET") => "Encerrado (prorr.)".into(),
                Some(d) if d.contains("Pen") || d.contains("PEN") => "Encerrado (pên.)".into(),
                _ => "Encerrado".into(),
            },
            MatchState::Postponed => "Adiado".into(),
            MatchState::Canceled => "Cancelado".into(),
            MatchState::Suspended => "Suspenso".into(),
            MatchState::Scheduled => when_label(self.start, self.time_valid),
        }
    }
}

// ---------------------------------------------------------------------------
// Datas no fuso do sistema
// ---------------------------------------------------------------------------

const WEEKDAYS: [&str; 7] = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];

fn hour_label(dt: DateTime<Local>) -> String {
    if dt.minute() == 0 {
        format!("{}h", dt.hour())
    } else {
        format!("{}h{:02}", dt.hour(), dt.minute())
    }
}

fn day_label(dt: DateTime<Local>) -> String {
    let today = Local::now().date_naive();
    let date = dt.date_naive();
    let diff = (date - today).num_days();
    match diff {
        0 => "hoje".into(),
        1 => "amanhã".into(),
        -1 => "ontem".into(),
        2..=6 => WEEKDAYS[date.weekday().num_days_from_monday() as usize].into(),
        _ => format!("{:02}/{:02}", date.day(), date.month()),
    }
}

/// "dom, 16h", "hoje, 21h30" ou "a definir".
pub fn when_label(start: DateTime<Utc>, time_valid: bool) -> String {
    let local = start.with_timezone(&Local);
    if time_valid {
        format!("{}, {}", day_label(local), hour_label(local))
    } else if (local.date_naive() - Local::now().date_naive()).num_days() > 0 {
        format!("{}, a definir", day_label(local))
    } else {
        "a definir".into()
    }
}

pub fn clock_label(t: DateTime<Utc>) -> String {
    let local = t.with_timezone(&Local);
    format!(
        "{} às {:02}:{:02}",
        day_label(local),
        local.hour(),
        local.minute()
    )
}

// ---------------------------------------------------------------------------
// Seleção do que mostrar
// ---------------------------------------------------------------------------

/// Desempate alfabético estável: competição, mandante, visitante, id.
fn alpha(a: &Match, b: &Match) -> std::cmp::Ordering {
    let key = |m: &Match| {
        (
            m.league.to_lowercase(),
            m.home.name.to_lowercase(),
            m.away.name.to_lowercase(),
        )
    };
    key(a).cmp(&key(b)).then_with(|| a.id.cmp(&b.id))
}

/// Partidas separadas para o pop-up.
#[derive(Default)]
pub struct Sections<'a> {
    pub live: Vec<&'a Match>,
    pub upcoming: Vec<&'a Match>,
    pub recent: Vec<&'a Match>,
}

/// Filtra pela união "Meus Times ∪ ligas marcadas" e ordena cada seção.
pub fn sections<'a>(matches: &'a [Match], cfg: &Config) -> Sections<'a> {
    let fav = |m: &Match| cfg.is_fav(m);
    let relevant = |m: &&Match| fav(m) || cfg.leagues.contains(&m.league_slug);

    let now = Utc::now();
    let mut out = Sections::default();
    for m in matches.iter().filter(relevant) {
        match m.state {
            MatchState::Live | MatchState::HalfTime => out.live.push(m),
            MatchState::Finished | MatchState::Canceled => {
                if now - m.start < Duration::days(7) || fav(m) {
                    out.recent.push(m);
                }
            }
            MatchState::Scheduled | MatchState::Postponed | MatchState::Suspended => {
                // Jogo "agendado" muito no passado: a fonte não atualizou; não exibir.
                if m.start > now - Duration::hours(4) {
                    out.upcoming.push(m);
                }
            }
        }
    }
    // Ordem sempre igual entre atualizações: horário, depois Meus Times,
    // depois competição e mandante em ordem alfabética (id só como último desempate).
    out.live.sort_by(|a, b| {
        (!fav(a), a.start)
            .cmp(&(!fav(b), b.start))
            .then_with(|| alpha(a, b))
    });
    out.upcoming.sort_by(|a, b| {
        (a.start, !fav(a))
            .cmp(&(b.start, !fav(b)))
            .then_with(|| alpha(a, b))
    });
    out.recent
        .sort_by(|a, b| b.start.cmp(&a.start).then_with(|| alpha(a, b)));

    // Resultados dos times ficam no máximo 3 por time entre os recentes das ligas.
    let mut fav_seen = 0;
    out.recent.retain(|m| {
        if fav(m) && !cfg.leagues.contains(&m.league_slug) {
            fav_seen += 1;
            fav_seen <= 3 * cfg.teams.len().max(1)
        } else {
            true
        }
    });
    out.recent.truncate(12);

    // Até 15 próximos jogos, mas os próximos de cada um dos Meus Times nunca são cortados.
    let mut idx = 0;
    let mut fav_kept = 0;
    out.upcoming.retain(|m| {
        idx += 1;
        let keep_fav = fav(m) && fav_kept < 3 * cfg.teams.len().max(1);
        if keep_fav {
            fav_kept += 1;
        }
        idx <= 15 || keep_fav
    });
    out
}

/// Texto do botão no painel e indicação de partida ao vivo.
pub struct PanelLabel {
    pub text: String,
    pub live: bool,
}

pub fn panel_label(matches: &[Match], cfg: &Config) -> PanelLabel {
    let sec = sections(matches, cfg);
    let fav = |m: &Match| cfg.is_fav(m);

    if let Some(m) = sec.live.first() {
        // Se o primeiro é de um dos Meus Times, "+N" conta só os outros jogos
        // deles; senão, conta todos os outros jogos ao vivo.
        let extra = if fav(m) {
            sec.live.iter().filter(|o| fav(o)).count() - 1
        } else {
            sec.live.len() - 1
        };
        let mut text = format!("{} · {}", m.scoreline(), m.live_label());
        if extra > 0 {
            text.push_str(&format!(" +{extra}"));
        }
        return PanelLabel { text, live: true };
    }

    let next_fav = sec
        .upcoming
        .iter()
        .find(|m| fav(m) && m.state == MatchState::Scheduled);
    let next_any = sec
        .upcoming
        .iter()
        .find(|m| m.state == MatchState::Scheduled);
    if let Some(m) = next_fav.or(next_any) {
        return PanelLabel {
            text: format!("{} · {}", m.scoreline(), when_label(m.start, m.time_valid)),
            live: false,
        };
    }

    PanelLabel {
        text: if cfg.is_empty() {
            "Futebol Cosmic".into()
        } else {
            "Sem jogo marcado".into()
        },
        live: false,
    }
}

/// Quando consultar a fonte de novo.
pub fn refresh_interval(matches: &[Match], cfg: &Config) -> std::time::Duration {
    let now = Utc::now();
    let hot = matches
        .iter()
        .filter(|m| cfg.is_fav(m) || cfg.leagues.contains(&m.league_slug))
        .any(|m| {
            m.is_live()
                || (m.state == MatchState::Scheduled
                    && m.start - now < Duration::minutes(10)
                    && now - m.start < Duration::hours(3))
        });
    if hot {
        std::time::Duration::from_secs(60)
    } else {
        std::time::Duration::from_secs(15 * 60)
    }
}

// ---------------------------------------------------------------------------
// Cache local
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct MatchCache {
    pub updated: Option<DateTime<Utc>>,
    pub matches: Vec<Match>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct TeamCache {
    pub updated: Option<DateTime<Utc>>,
    pub teams: Vec<TeamInfo>,
}

pub fn data_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(crate::app::APP_ID)
}

fn load<T: for<'de> Deserialize<'de> + Default>(name: &str) -> T {
    std::fs::read(data_dir().join(name))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save<T: Serialize>(name: &str, value: &T) {
    let dir = data_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(value) {
        let tmp = dir.join(format!("{name}.tmp"));
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(tmp, dir.join(name));
        }
    }
}

impl MatchCache {
    pub fn load() -> Self {
        load("partidas.json")
    }
    pub fn save(&self) {
        save("partidas.json", self);
    }
}

impl TeamCache {
    pub fn load() -> Self {
        load("times.json")
    }
    pub fn save(&self) {
        save("times.json", self);
    }
}
