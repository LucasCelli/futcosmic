// SPDX-License-Identifier: GPL-3.0-only

//! Monta a lista de partidas a partir da configuração e do cache.

use std::collections::{HashMap, HashSet};

use chrono::{Duration, Local, Utc};

use crate::config::Config;
use crate::espn;
use crate::model::{Match, MatchState};

/// Consulta a fonte e devolve a lista mesclada com o cache.
///
/// Erros parciais (uma liga falhou) mantêm os dados antigos daquela parte.
/// Só devolve `Err` quando nenhuma consulta deu certo.
pub async fn refresh(cfg: Config, cached: Vec<Match>) -> Result<Vec<Match>, String> {
    let now = Utc::now();
    let window_start = now - Duration::days(7);
    let window_end = now + Duration::days(8);
    let mut months: Vec<String> = Vec::new();
    for t in [window_start, now, window_end] {
        let m = t.with_timezone(&Local).format("%Y%m").to_string();
        if !months.contains(&m) {
            months.push(m);
        }
    }

    let mut fetched: Vec<Match> = Vec::new();
    let mut ok = 0usize;
    let mut last_err = None;
    let mut record = |res: Result<Vec<Match>, String>, out: &mut Vec<Match>| match res {
        Ok(v) => {
            ok += 1;
            out.extend(v);
        }
        Err(e) => last_err = Some(e),
    };

    // 1. Ligas acompanhadas, em paralelo.
    let league_reqs = cfg
        .leagues
        .iter()
        .flat_map(|slug| months.iter().map(move |m| espn::league_matches(slug, m)));
    for res in futures::future::join_all(league_reqs).await {
        record(
            res.map(|mut v| {
                v.retain(|m| m.start >= window_start && m.start <= window_end);
                v
            }),
            &mut fetched,
        );
    }

    // 2. Meus Times: agenda em todas as competições + resultados da liga de origem.
    let team_reqs = cfg.teams.iter().map(|team| async move {
        futures::join!(
            espn::team_fixtures(&team.id),
            espn::team_results(&team.id, &team.league_slug)
        )
    });
    for (fixtures, results) in futures::future::join_all(team_reqs).await {
        record(fixtures, &mut fetched);
        record(
            results.map(|mut v| {
                v.retain(|m| m.state != MatchState::Scheduled);
                v.sort_by_key(|m| std::cmp::Reverse(m.start));
                v.truncate(5);
                v
            }),
            &mut fetched,
        );
    }

    // 3. Jogo de um dos times perto do horário numa competição não marcada:
    //    consultar o placar dessa competição no dia do jogo.
    if !cfg.teams.is_empty() {
        let tracked: HashSet<&str> = cfg.leagues.iter().map(String::as_str).collect();
        let mut pending: Vec<(String, String)> = Vec::new();
        for m in fetched.iter().chain(cached.iter()) {
            let near = m.start - now < Duration::minutes(15) && now - m.start < Duration::hours(4);
            let open = !matches!(m.state, MatchState::Finished | MatchState::Canceled);
            if cfg.is_fav(m) && near && open && !tracked.contains(m.league_slug.as_str()) {
                let day = m.start.with_timezone(&Local).format("%Y%m%d").to_string();
                let key = (m.league_slug.clone(), day);
                if !pending.contains(&key) {
                    pending.push(key);
                }
            }
        }
        for (slug, day) in pending {
            record(
                espn::league_matches(&slug, &day).await.map(|mut v| {
                    v.retain(|m| cfg.is_fav(m));
                    v
                }),
                &mut fetched,
            );
        }
    }

    if ok == 0 && !cfg.is_empty() {
        return Err(last_err.unwrap_or_else(|| "sem resposta da fonte".into()));
    }

    // Mesclar: o dado novo vence; do cache ficam só partidas ainda relevantes.
    let mut by_id: HashMap<String, Match> = HashMap::new();
    for m in cached {
        let relevant = cfg.leagues.contains(&m.league_slug) || cfg.is_fav(&m);
        let recent = now - m.start < Duration::days(10) && m.start - now < Duration::days(90);
        if relevant && recent {
            by_id.insert(m.id.clone(), m);
        }
    }
    for m in fetched {
        // A agenda "all" às vezes chega sem placar enquanto o scoreboard já tem:
        // não substituir um dado mais completo por um mais pobre do mesmo jogo.
        if let Some(old) = by_id.get(&m.id)
            && m.state == MatchState::Scheduled
            && old.state != MatchState::Scheduled
            && old.start == m.start
        {
            continue;
        }
        by_id.insert(m.id.clone(), m);
    }
    let mut out: Vec<Match> = by_id.into_values().collect();
    out.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
    Ok(out)
}
