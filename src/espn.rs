// SPDX-License-Identifier: GPL-3.0-only

//! Cliente dos endpoints públicos da ESPN (sem conta nem chave).
//!
//! A ESPN não documenta oficialmente esses endpoints; eles podem mudar sem aviso.
//! Todo o acesso fica concentrado aqui para facilitar trocar de fonte depois.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::model::{Match, MatchState, Team, TeamInfo};

const BASE: &str = "https://site.api.espn.com/apis/site/v2/sports/soccer";

/// Competição conhecida pelo applet.
pub struct League {
    pub slug: &'static str,
    pub name: &'static str,
    pub region: &'static str,
}

const fn l(slug: &'static str, name: &'static str, region: &'static str) -> League {
    League { slug, name, region }
}

/// Catálogo de competições. A ordem define a liga "de origem" de cada time
/// (a primeira em que ele aparece), por isso as ligas nacionais vêm primeiro.
pub const LEAGUES: &[League] = &[
    l("bra.1", "Brasileirão Série A", "Brasil"),
    l("bra.2", "Brasileirão Série B", "Brasil"),
    l("bra.copa_do_brazil", "Copa do Brasil", "Brasil"),
    l("bra.camp.paulista", "Campeonato Paulista", "Brasil"),
    l("bra.camp.carioca", "Campeonato Carioca", "Brasil"),
    l("bra.camp.mineiro", "Campeonato Mineiro", "Brasil"),
    l("bra.camp.gaucho", "Campeonato Gaúcho", "Brasil"),
    l("arg.1", "Liga Profesional", "Argentina"),
    l("eng.1", "Premier League", "Inglaterra"),
    l("eng.2", "Championship", "Inglaterra"),
    l("eng.fa", "FA Cup", "Inglaterra"),
    l("eng.league_cup", "Copa da Liga Inglesa", "Inglaterra"),
    l("esp.1", "LaLiga", "Espanha"),
    l("esp.copa_del_rey", "Copa do Rei", "Espanha"),
    l("ita.1", "Serie A Italiana", "Itália"),
    l("ger.1", "Bundesliga", "Alemanha"),
    l("fra.1", "Ligue 1", "França"),
    l("por.1", "Primeira Liga", "Portugal"),
    l("ned.1", "Eredivisie", "Holanda"),
    l("usa.1", "MLS", "Estados Unidos"),
    l("mex.1", "Liga MX", "México"),
    l("conmebol.libertadores", "Libertadores", "América do Sul"),
    l("conmebol.sudamericana", "Sul-Americana", "América do Sul"),
    l("conmebol.recopa", "Recopa Sul-Americana", "América do Sul"),
    l("conmebol.america", "Copa América", "América do Sul"),
    l(
        "fifa.worldq.conmebol",
        "Eliminatórias Sul-Americanas",
        "América do Sul",
    ),
    l("uefa.champions", "Champions League", "Europa"),
    l("uefa.europa", "Europa League", "Europa"),
    l("uefa.europa.conf", "Conference League", "Europa"),
    l("uefa.nations", "Liga das Nações", "Europa"),
    l("fifa.world", "Copa do Mundo", "Mundo"),
    l("fifa.cwc", "Mundial de Clubes", "Mundo"),
    l("fifa.friendly", "Amistosos internacionais", "Mundo"),
];

pub fn league_name(slug: &str) -> Option<&'static str> {
    LEAGUES.iter().find(|l| l.slug == slug).map(|l| l.name)
}

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!(
                "cosmic-ext-applet-futebol/",
                env!("CARGO_PKG_VERSION")
            ))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("cliente HTTP")
    })
}

async fn get(path: &str) -> Result<Value, String> {
    let url = format!("{BASE}/{path}");
    let resp = client().get(&url).send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status} em {path}"));
    }
    resp.json::<Value>().await.map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Conversão do JSON da ESPN
// ---------------------------------------------------------------------------

fn s(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn team_from(v: &Value) -> Option<Team> {
    Some(Team {
        id: s(&v["id"])?,
        abbr: s(&v["abbreviation"]).unwrap_or_default(),
        name: s(&v["shortDisplayName"])
            .or_else(|| s(&v["displayName"]))
            .unwrap_or_default(),
    })
}

/// Placar pode vir como texto (scoreboard) ou objeto (schedule).
fn score_from(v: &Value) -> Option<u32> {
    match v {
        Value::String(t) => t.parse().ok(),
        Value::Number(n) => n.as_f64().map(|f| f as u32),
        Value::Object(_) => v["displayValue"]
            .as_str()
            .and_then(|t| t.parse().ok())
            .or_else(|| v["value"].as_f64().map(|f| f as u32)),
        _ => None,
    }
}

fn parse_date(v: &Value) -> Option<DateTime<Utc>> {
    let raw = v.as_str()?;
    DateTime::parse_from_rfc3339(raw)
        .or_else(|_| DateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M%#z"))
        .map(|d| d.with_timezone(&Utc))
        .ok()
}

fn state_from(status: &Value) -> MatchState {
    let ty = &status["type"];
    let name = ty["name"].as_str().unwrap_or_default();
    let state = ty["state"].as_str().unwrap_or_default();
    match name {
        "STATUS_POSTPONED" => MatchState::Postponed,
        "STATUS_CANCELED" | "STATUS_ABANDONED" | "STATUS_FORFEIT" => MatchState::Canceled,
        "STATUS_SUSPENDED" | "STATUS_DELAYED" | "STATUS_RAIN_DELAY" => MatchState::Suspended,
        "STATUS_HALFTIME" => MatchState::HalfTime,
        _ => match state {
            "in" => MatchState::Live,
            "post" => MatchState::Finished,
            _ => MatchState::Scheduled,
        },
    }
}

/// Converte um evento (de scoreboard ou schedule) em [`Match`].
fn match_from(event: &Value, league_slug: Option<&str>) -> Option<Match> {
    let comp = &event["competitions"][0];
    let slug = league_slug
        .map(str::to_owned)
        .or_else(|| s(&event["league"]["slug"]))
        .unwrap_or_default();
    let league = league_name(&slug)
        .map(str::to_owned)
        .or_else(|| s(&event["league"]["name"]))
        .unwrap_or_else(|| slug.clone());

    let competitors = comp["competitors"].as_array()?;
    let side = |which: &str| competitors.iter().find(|c| c["homeAway"] == which);
    let home = side("home").or(competitors.first())?;
    let away = side("away").or(competitors.get(1))?;

    let status = if comp["status"].is_object() {
        &comp["status"]
    } else {
        &event["status"]
    };
    let state = state_from(status);
    let has_score = matches!(
        state,
        MatchState::Live | MatchState::HalfTime | MatchState::Finished | MatchState::Suspended
    );

    let clock = status["displayClock"]
        .as_str()
        .filter(|c| !c.is_empty() && *c != "0'" && *c != "0:00")
        .map(str::to_owned);

    let time_valid = event["timeValid"]
        .as_bool()
        .or_else(|| comp["timeValid"].as_bool())
        .unwrap_or(true);

    Some(Match {
        id: s(&event["id"])?,
        league_slug: slug,
        league,
        home: team_from(&home["team"])?,
        away: team_from(&away["team"])?,
        start: parse_date(&event["date"])?,
        time_valid,
        state,
        clock,
        detail: s(&status["type"]["shortDetail"]),
        home_score: if has_score {
            score_from(&home["score"])
        } else {
            None
        },
        away_score: if has_score {
            score_from(&away["score"])
        } else {
            None
        },
    })
}

fn events(v: &Value, league_slug: Option<&str>) -> Vec<Match> {
    v["events"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|e| match_from(e, league_slug))
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Consultas
// ---------------------------------------------------------------------------

/// Jogos de uma competição num dia (AAAAMMDD) ou mês inteiro (AAAAMM).
///
/// A fonte não aceita intervalos de dias, por isso a janela é montada
/// com consultas mensais e filtrada localmente.
pub async fn league_matches(slug: &str, period: &str) -> Result<Vec<Match>, String> {
    let v = get(&format!("{slug}/scoreboard?dates={period}&limit=500")).await?;
    Ok(events(&v, Some(slug)))
}

/// Próximos jogos do time em todas as competições cobertas pela fonte.
pub async fn team_fixtures(team_id: &str) -> Result<Vec<Match>, String> {
    let v = get(&format!("all/teams/{team_id}/schedule?fixture=true")).await?;
    Ok(events(&v, None))
}

/// Resultados da temporada do time na liga de origem.
pub async fn team_results(team_id: &str, league_slug: &str) -> Result<Vec<Match>, String> {
    let v = get(&format!("{league_slug}/teams/{team_id}/schedule")).await?;
    Ok(events(&v, None))
}

/// Lista de times de todas as competições do catálogo (para a busca de "Meus Times").
pub async fn all_teams() -> Result<Vec<TeamInfo>, String> {
    let requests = LEAGUES
        .iter()
        .map(|league| async move { (league.slug, get(&format!("{}/teams", league.slug)).await) });
    let results = futures::future::join_all(requests).await;

    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<TeamInfo> = Vec::new();
    let mut errors = 0;
    // join_all mantém a ordem do catálogo, então a primeira liga vence.
    for (slug, res) in results {
        let Ok(v) = res else {
            errors += 1;
            continue;
        };
        let Some(teams) = v["sports"][0]["leagues"][0]["teams"].as_array() else {
            continue;
        };
        for t in teams {
            let t = &t["team"];
            let Some(team) = team_from(t) else { continue };
            if seen.contains_key(&team.id) {
                continue;
            }
            seen.insert(team.id.clone(), out.len());
            out.push(TeamInfo {
                id: team.id,
                abbr: team.abbr,
                name: s(&t["displayName"]).unwrap_or(team.name),
                league_slug: slug.to_owned(),
            });
        }
    }
    if out.is_empty() && errors > 0 {
        return Err("não foi possível baixar a lista de times".into());
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    Ok(out)
}

/// Cor de acento de cada competição (inspirada na identidade visual dela),
/// em tons médios para ficar legível tanto no tema claro quanto no escuro.
pub fn league_color(slug: &str) -> Option<u32> {
    Some(match slug {
        "bra.1" => 0x3DA35D,                 // verde Brasileirão
        "bra.2" => 0x26A69A,                 // verde-azulado Série B
        "bra.copa_do_brazil" => 0xD4A017,    // dourado
        "bra.camp.paulista" => 0xE53935,     // vermelho
        "bra.camp.carioca" => 0xEF6C00,      // laranja
        "bra.camp.mineiro" => 0xB45CD8,      // roxo
        "bra.camp.gaucho" => 0xC0392B,       // vermelho escuro
        "arg.1" => 0x4FA3DC,                 // azul celeste
        "eng.1" => 0x9B59D0,                 // roxo Premier League
        "eng.2" => 0x4A7BD0,                 // azul
        "eng.fa" => 0xD32F2F,                // vermelho
        "eng.league_cup" => 0x43A047,        // verde
        "esp.1" => 0xFF4B44,                 // coral LaLiga
        "esp.copa_del_rey" => 0xC9A227,      // dourado
        "ita.1" => 0x3B82F6,                 // azul Serie A
        "ger.1" => 0xF04438,                 // vermelho Bundesliga
        "fra.1" => 0x8BC34A,                 // verde-limão Ligue 1
        "por.1" => 0x1DB16E,                 // verde
        "ned.1" => 0xFF6B00,                 // laranja
        "usa.1" => 0x3A6FD8,                 // azul MLS
        "mex.1" => 0x00897B,                 // verde-azulado
        "conmebol.libertadores" => 0xD4AF37, // ouro Libertadores
        "conmebol.sudamericana" => 0x2D9CDB, // azul
        "conmebol.recopa" => 0xB8860B,       // dourado escuro
        "conmebol.america" => 0xE63946,      // vermelho
        "fifa.worldq.conmebol" => 0x5C6BC0,  // índigo
        "uefa.champions" => 0x5B8DEF,        // azul Champions
        "uefa.europa" => 0xF58220,           // laranja Europa League
        "uefa.europa.conf" => 0x2ECC71,      // verde Conference
        "uefa.nations" => 0x6C7BD8,          // azul-violeta
        "fifa.world" => 0xD4A017,            // dourado
        "fifa.cwc" => 0x2F80ED,              // azul
        "fifa.friendly" => 0x9E9E9E,         // cinza
        _ => return None,
    })
}
