// SPDX-License-Identifier: GPL-3.0-only

mod app;
mod config;
mod espn;
mod fetch;
mod model;

fn main() -> cosmic::iced::Result {
    if std::env::args().any(|a| a == "--verificar") {
        verify();
        return Ok(());
    }
    cosmic::applet::run::<app::AppModel>(())
}

/// Diagnóstico em terminal: consulta a fonte com a configuração salva
/// (ou time/ligas passados por variável de ambiente) e imprime o resultado.
fn verify() {
    use cosmic::cosmic_config::{self, CosmicConfigEntry};
    let mut cfg = cosmic_config::Config::new(app::APP_ID, config::Config::VERSION)
        .ok()
        .map(|ctx| config::Config::get_entry(&ctx).unwrap_or_else(|(_, c)| c))
        .unwrap_or_default();
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    if let Ok(names) = std::env::var("FUT_TIMES") {
        let teams = rt.block_on(espn::all_teams()).expect("lista de times");
        cfg.teams = names
            .split(',')
            .filter_map(|n| {
                teams
                    .iter()
                    .find(|t| t.name.eq_ignore_ascii_case(n.trim()))
                    .cloned()
            })
            .collect();
        println!(
            "times: {:?}",
            cfg.teams.iter().map(|t| &t.name).collect::<Vec<_>>()
        );
    }
    if let Ok(l) = std::env::var("FUT_LIGAS") {
        cfg.leagues = l.split(',').map(str::to_owned).collect();
    }
    let matches = match rt.block_on(fetch::refresh(cfg.clone(), Vec::new())) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("erro: {e}");
            return;
        }
    };
    println!("partidas carregadas: {}", matches.len());
    println!("painel: {}", model::panel_label(&matches, &cfg).text);
    let sec = model::sections(&matches, &cfg);
    for (title, list) in [
        ("AO VIVO", &sec.live),
        ("PRÓXIMOS", &sec.upcoming),
        ("RESULTADOS", &sec.recent),
    ] {
        println!("\n{title}");
        for m in list {
            println!("  [{}] {} · {}", m.league, m.scoreline(), m.status_label());
        }
    }
}
