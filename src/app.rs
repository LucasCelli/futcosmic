// SPDX-License-Identifier: GPL-3.0-only

use std::time::{Duration, Instant};

use chrono::Utc;
use cosmic::cosmic_config::{self, CosmicConfigEntry};
use cosmic::iced::platform_specific::shell::wayland::commands::popup::destroy_popup;
use cosmic::iced::{Alignment, Length, Limits, Subscription, window::Id};
use cosmic::prelude::*;
use cosmic::surface::action::LiveSettings;
use cosmic::widget::{self, segmented_button};

use crate::config::Config;
use crate::espn;
use crate::model::{self, Match, MatchCache, TeamCache, TeamInfo};

pub const APP_ID: &str = "io.github.LucasCelli.cosmic-ext-applet-futebol";

const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");
const ISSUES_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues");

const BALL_SVG: &[u8] =
    include_bytes!("../data/io.github.LucasCelli.cosmic-ext-applet-futebol-symbolic.svg");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Games,
    Team,
    Leagues,
}

pub struct AppModel {
    core: cosmic::Core,
    popup: Option<Id>,
    config: Config,
    config_handler: Option<cosmic_config::Config>,

    matches: Vec<Match>,
    updated: Option<chrono::DateTime<Utc>>,
    error: Option<String>,
    loading: bool,
    last_attempt: Option<Instant>,
    generation: u64,

    page: Page,
    /// Tela "Sobre" aberta pelo botão de informações.
    show_about: bool,
    tabs: segmented_button::SingleSelectModel,
    team_query: String,
    league_query: String,
    teams: TeamCache,
    teams_loading: bool,
    teams_error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    TogglePopup,
    PopupClosed(Id),
    Surface(cosmic::surface::Action<Message>),
    Tick,
    Refresh,
    Refreshed(u64, Result<Vec<Match>, String>),
    UpdateConfig(Config),
    Tab(segmented_button::Entity),
    TeamQuery(String),
    /// Adiciona o time aos Meus Times, ou remove se já estiver lá.
    ToggleTeam(TeamInfo),
    RemoveTeam(String),
    LeagueQuery(String),
    ToggleLeague(String, bool),
    TeamsLoaded(Result<Vec<TeamInfo>, String>),
    ToggleAbout,
    OpenUrl(&'static str),
}

fn ball_icon() -> widget::icon::Handle {
    widget::icon::from_svg_bytes(BALL_SVG).symbolic(true)
}

/// Compara sem acento e sem diferenciar maiúsculas.
fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

impl AppModel {
    /// Atualização periódica: não duplica uma consulta em andamento.
    fn start_refresh(&mut self) -> Task<cosmic::Action<Message>> {
        if self.loading {
            return Task::none();
        }
        self.force_refresh()
    }

    /// Atualização após mudar as escolhas: descarta o resultado em andamento.
    fn force_refresh(&mut self) -> Task<cosmic::Action<Message>> {
        self.loading = true;
        self.generation += 1;
        self.last_attempt = Some(Instant::now());
        let generation = self.generation;
        let cfg = self.config.clone();
        let cached = self.matches.clone();
        Task::perform(crate::fetch::refresh(cfg, cached), move |r| {
            cosmic::Action::App(Message::Refreshed(generation, r))
        })
    }

    fn load_teams(&mut self) -> Task<cosmic::Action<Message>> {
        let stale = self
            .teams
            .updated
            .is_none_or(|t| Utc::now() - t > chrono::Duration::days(30));
        if self.teams_loading || !(self.teams.teams.is_empty() || stale) {
            return Task::none();
        }
        self.teams_loading = true;
        self.teams_error = None;
        Task::perform(espn::all_teams(), |r| {
            cosmic::Action::App(Message::TeamsLoaded(r))
        })
    }

    fn save_config(&mut self) {
        if let Some(handler) = &self.config_handler
            && let Err(err) = self.config.write_entry(handler)
        {
            eprintln!("erro ao salvar configuração: {err}");
        }
    }

    // ---------------------------------------------------------------- views
    //
    // Mesmo esquema visual do CodexBar e dos applets oficiais: título de seção
    // sobre um cartão (`Container::Card`), margem lateral de 16 px, e pop-up
    // aberto via ação de superfície do libcosmic (fundo com vidro fosco).

    /// Um jogo = um bloco com borda suave. Com placar: um time por linha,
    /// separados por uma divisória. Sem placar: "Mandante × Visitante" numa linha.
    fn match_row<'a>(&self, m: &'a Match, highlight: bool) -> Element<'a, Message> {
        let has_fav = highlight && self.config.is_fav(m);

        // O destaque do time preferido fica só na borda do bloco.
        let name = |team: &'a model::Team| widget::text::body(team.name.clone());

        let status = widget::text::caption(m.status_label());
        let status: Element<'a, Message> = if m.is_live() {
            status
                .font(cosmic::font::semibold())
                .class(cosmic::theme::Text::Accent)
                .into()
        } else {
            status.into()
        };
        let top =
            widget::row::with_children(vec![league_label(m), status]).align_y(Alignment::Center);

        let body: Element<'a, Message> = match (m.home_score, m.away_score) {
            (Some(hs), Some(as_)) => {
                let line = |team: &'a model::Team, score: u32| -> Element<'a, Message> {
                    widget::row::with_children(vec![
                        name(team).width(Length::Fill).into(),
                        widget::text::body(score.to_string())
                            .font(cosmic::font::bold())
                            .into(),
                    ])
                    .align_y(Alignment::Center)
                    .into()
                };
                widget::column::with_children(vec![
                    line(&m.home, hs),
                    widget::divider::horizontal::light().into(),
                    line(&m.away, as_),
                ])
                .spacing(6)
                .into()
            }
            _ => widget::row::with_children(vec![
                name(&m.home).into(),
                widget::text::body("×").into(),
                name(&m.away).into(),
            ])
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        };

        widget::container(widget::column::with_children(vec![top.into(), body]).spacing(6))
            .padding([10, 14])
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(move |theme| {
                let cosmic = theme.cosmic();
                let bg = cosmic.background(theme.transparent);
                let mut border: cosmic::iced::Color = if has_fav {
                    cosmic.accent_color().into()
                } else {
                    bg.divider.into()
                };
                if has_fav {
                    border.a = 0.7;
                }
                widget::container::Style {
                    text_color: Some(bg.component.on.into()),
                    icon_color: Some(bg.component.on.into()),
                    background: Some(cosmic::iced::Color::from(bg.component.base).into()),
                    border: cosmic::iced::Border {
                        radius: cosmic.corner_radii.radius_s.into(),
                        width: 1.0,
                        color: border,
                    },
                    ..Default::default()
                }
            }))
            .into()
    }

    fn games_page(&self) -> Vec<Element<'_, Message>> {
        if self.config.is_empty() {
            return vec![card(vec![
                widget::text::body(
                    "Escolha seu time ou marque ligas nas abas acima para ver jogos aqui.",
                )
                .into(),
            ])];
        }
        let sec = model::sections(&self.matches, &self.config);
        let mut out: Vec<Element<'_, Message>> = Vec::new();
        // Em "Próximos jogos" a borda de destaque dos Meus Times não é usada.
        for (title, items, highlight) in [
            ("Ao vivo", &sec.live, true),
            ("Próximos jogos", &sec.upcoming, false),
            ("Resultados recentes", &sec.recent, true),
        ] {
            if items.is_empty() {
                continue;
            }
            let blocks: Vec<Element<'_, Message>> =
                items.iter().map(|m| self.match_row(m, highlight)).collect();
            out.push(section(
                title,
                widget::column::with_children(blocks).spacing(8).into(),
            ));
        }
        if out.is_empty() {
            out.push(card(vec![
                widget::text::body(if self.loading {
                    "Carregando jogos…"
                } else {
                    "Nenhum jogo nos próximos dias para as escolhas atuais."
                })
                .into(),
            ]));
        }
        out
    }

    fn team_page(&self) -> Vec<Element<'_, Message>> {
        let mut out: Vec<Element<'_, Message>> = Vec::new();

        let mut chosen: Vec<Element<'_, Message>> = Vec::new();
        for (i, team) in self.config.teams.iter().enumerate() {
            if i > 0 {
                chosen.push(widget::divider::horizontal::light().into());
            }
            let league = espn::league_name(&team.league_slug).unwrap_or(&team.league_slug);
            chosen.push(
                widget::row::with_children(vec![
                    widget::column::with_children(vec![
                        widget::text::body(team.name.clone())
                            .font(cosmic::font::semibold())
                            .into(),
                        widget::text::caption(format!("{} · {league}", team.abbr)).into(),
                    ])
                    .width(Length::Fill)
                    .into(),
                    widget::button::text("Remover")
                        .on_press(Message::RemoveTeam(team.id.clone()))
                        .into(),
                ])
                .align_y(Alignment::Center)
                .into(),
            );
        }
        if chosen.is_empty() {
            chosen.push(
                widget::text::caption(
                    "Nenhum time escolhido. Busque abaixo e adicione quantos quiser: os jogos deles aparecem em todas as competições cobertas, mesmo nas ligas não marcadas.",
                )
                .into(),
            );
        }
        out.push(section("Meus Times", card(chosen)));

        out.push(
            widget::search_input("Buscar time…", &self.team_query)
                .on_input(Message::TeamQuery)
                .on_clear(Message::TeamQuery(String::new()))
                .into(),
        );

        if self.teams_loading && self.teams.teams.is_empty() {
            out.push(card(vec![
                widget::text::body("Baixando lista de times…").into(),
            ]));
            return out;
        }
        if let Some(err) = &self.teams_error {
            out.push(widget::text::caption(format!("Falha ao baixar times: {err}")).into());
        }

        let q = fold(self.team_query.trim());
        if q.is_empty() {
            return out;
        }
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        for t in self
            .teams
            .teams
            .iter()
            .filter(|t| fold(&t.name).contains(&q) || fold(&t.abbr) == q)
            .take(40)
        {
            let league = espn::league_name(&t.league_slug).unwrap_or(&t.league_slug);
            let selected = self.config.is_fav_team(&t.id);
            let mut row = widget::row::with_children(vec![
                widget::column::with_children(vec![
                    widget::text::body(t.name.clone()).into(),
                    widget::text::caption(format!("{} · {league}", t.abbr)).into(),
                ])
                .width(Length::Fill)
                .into(),
            ])
            .align_y(Alignment::Center);
            if selected {
                row = row.push(widget::icon::from_name("object-select-symbolic").size(16));
            } else {
                row = row.push(widget::icon::from_name("list-add-symbolic").size(16));
            }
            items.push(
                cosmic::applet::menu_button(row)
                    .on_press(Message::ToggleTeam(t.clone()))
                    .into(),
            );
        }
        if items.is_empty() {
            out.push(card(vec![
                widget::text::body("Nenhum time encontrado.").into(),
            ]));
        } else {
            out.push(section("Resultados", menu_card(items)));
        }
        out
    }

    fn leagues_page(&self) -> Vec<Element<'_, Message>> {
        let mut out: Vec<Element<'_, Message>> = vec![
            widget::search_input("Buscar liga ou país…", &self.league_query)
                .on_input(Message::LeagueQuery)
                .on_clear(Message::LeagueQuery(String::new()))
                .into(),
        ];
        let q = fold(self.league_query.trim());
        let mut region: Option<&'static str> = None;
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        let leagues = espn::LEAGUES
            .iter()
            .filter(|l| q.is_empty() || fold(l.name).contains(&q) || fold(l.region).contains(&q));
        for league in leagues {
            if region != Some(league.region) {
                if let Some(r) = region {
                    out.push(section(r, menu_card(std::mem::take(&mut items))));
                }
                region = Some(league.region);
            }
            let checked = self.config.leagues.iter().any(|s| s == league.slug);
            let slug = league.slug.to_owned();
            let toggle_slug = slug.clone();
            items.push(
                cosmic::applet::menu_button(
                    widget::row::with_children(vec![
                        widget::text::body(league.name).width(Length::Fill).into(),
                        widget::checkbox(checked)
                            .on_toggle(move |v| Message::ToggleLeague(toggle_slug.clone(), v))
                            .into(),
                    ])
                    .align_y(Alignment::Center),
                )
                .on_press(Message::ToggleLeague(slug, !checked))
                .into(),
            );
        }
        match region {
            Some(r) => out.push(section(r, menu_card(items))),
            None => out.push(card(vec![
                widget::text::body("Nenhuma liga encontrada.").into(),
            ])),
        }
        out
    }

    fn about_page(&self) -> Vec<Element<'_, Message>> {
        let link = |label: &'static str, icon: &'static str, url: &'static str| {
            Element::from(
                cosmic::applet::menu_button(
                    widget::row::with_children(vec![
                        widget::icon::from_name(icon).size(16).into(),
                        widget::text::body(label).width(Length::Fill).into(),
                        widget::icon::from_name("external-link-symbolic")
                            .size(16)
                            .into(),
                    ])
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::OpenUrl(url)),
            )
        };
        vec![
            card(vec![
                widget::row::with_children(vec![
                    widget::icon(ball_icon()).size(40).into(),
                    widget::column::with_children(vec![
                        widget::text::title4("FutTracker").into(),
                        widget::text::caption(concat!("Versão ", env!("CARGO_PKG_VERSION"))).into(),
                    ])
                    .into(),
                ])
                .spacing(14)
                .align_y(Alignment::Center)
                .into(),
                widget::text::body(
                    "Placar ao vivo, agenda e resultados dos seus times e ligas, para o desktop COSMIC™.",
                )
                .into(),
            ]),
            section(
                "Autoria",
                card(vec![
                    widget::text::body("Lucas Celli").font(cosmic::font::semibold()).into(),
                    widget::text::caption("Software livre sob a licença GPL-3.0").into(),
                ]),
            ),
            section(
                "Links",
                menu_card(vec![
                    link("Repositório no GitHub", "folder-remote-symbolic", REPO_URL),
                    link("Reportar um problema", "dialog-warning-symbolic", ISSUES_URL),
                ]),
            ),
            widget::text::caption(
                "Dados de placares: endpoints públicos da ESPN. Projeto independente, sem afiliação com a ESPN.",
            )
            .into(),
        ]
    }

    fn status_line(&self) -> String {
        let mut text = match self.updated {
            Some(t) => format!("Atualizado {}", model::clock_label(t)),
            None => "Ainda sem dados".to_owned(),
        };
        if self.loading {
            text.push_str(" · atualizando…");
        }
        text
    }
}

const MARGIN: u16 = 16;

/// Nome da competição na cor de acento dela.
fn league_label<'a>(m: &'a Match) -> Element<'a, Message> {
    let text = widget::text::caption(m.league.clone())
        .font(cosmic::font::semibold())
        .width(Length::Fill);
    match espn::league_color(&m.league_slug) {
        Some(rgb) => text
            .class(cosmic::theme::Text::Color(cosmic::iced::Color::from_rgb8(
                (rgb >> 16) as u8,
                (rgb >> 8) as u8,
                rgb as u8,
            )))
            .into(),
        None => text.into(),
    }
}

/// Título de seção acima de um cartão.
fn section<'a>(title: &'a str, content: Element<'a, Message>) -> Element<'a, Message> {
    widget::column::with_children(vec![widget::text::heading(title).into(), content])
        .spacing(8)
        .into()
}

/// Cartão com conteúdo informativo.
fn card<'a>(rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    widget::container(widget::column::with_children(rows).spacing(10))
        .padding(MARGIN)
        .width(Length::Fill)
        .class(cosmic::theme::Container::Card)
        .into()
}

/// Cartão com itens clicáveis (menu_button já traz o recuo lateral).
fn menu_card<'a>(rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    widget::container(widget::column::with_children(rows))
        .padding([6, 0])
        .width(Length::Fill)
        .class(cosmic::theme::Container::Card)
        .into()
}

impl cosmic::Application for AppModel {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &cosmic::Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut cosmic::Core {
        &mut self.core
    }

    fn init(
        core: cosmic::Core,
        _flags: Self::Flags,
    ) -> (Self, Task<cosmic::Action<Self::Message>>) {
        let config_handler = cosmic_config::Config::new(APP_ID, Config::VERSION).ok();
        let config = config_handler
            .as_ref()
            .map(|ctx| match Config::get_entry(ctx) {
                Ok(c) => c,
                Err((_errs, c)) => c,
            })
            .unwrap_or_default();

        let cache = MatchCache::load();
        let tabs = segmented_button::ModelBuilder::default()
            .insert(|b| b.text("Jogos").data(Page::Games).activate())
            .insert(|b| b.text("Meus Times").data(Page::Team))
            .insert(|b| b.text("Ligas").data(Page::Leagues))
            .build();

        let mut app = AppModel {
            core,
            popup: None,
            config,
            config_handler,
            matches: cache.matches,
            updated: cache.updated,
            error: None,
            loading: false,
            last_attempt: None,
            generation: 0,
            page: Page::Games,
            show_about: false,
            tabs,
            team_query: String::new(),
            league_query: String::new(),
            teams: TeamCache::load(),
            teams_loading: false,
            teams_error: None,
        };
        let task = app.start_refresh();
        (app, task)
    }

    fn on_close_requested(&self, id: Id) -> Option<Message> {
        Some(Message::PopupClosed(id))
    }

    fn view(&self) -> Element<'_, Message> {
        let label = model::panel_label(&self.matches, &self.config);
        let tooltip = if label.live {
            format!("Ao vivo: {}", label.text)
        } else {
            label.text.clone()
        };
        let live = label.live;
        let horizontal = self.core.applet.is_horizontal();
        let (icon_w, icon_h) = self.core.applet.suggested_size(true);
        let pad = self.core.applet.suggested_padding(true);

        let icon = widget::icon(ball_icon())
            .class(cosmic::theme::Svg::Custom(std::rc::Rc::new(move |theme| {
                cosmic::iced::widget::svg::Style {
                    color: Some(if live {
                        theme.cosmic().accent_color().into()
                    } else {
                        theme.cosmic().background(theme.transparent).on.into()
                    }),
                }
            })))
            .width(Length::Fixed(f32::from(icon_w)))
            .height(Length::Fixed(f32::from(icon_h)));

        // Mesmo esquema do applet de relógio: botão AppletIcon sem fundo próprio.
        let button = if horizontal {
            widget::button::custom(
                widget::row::with_children(vec![
                    icon.into(),
                    self.core.applet.text(label.text).into(),
                    widget::container(
                        widget::space::vertical()
                            .height(Length::Fixed(f32::from(icon_h + 2 * pad.1))),
                    )
                    .into(),
                ])
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([0, pad.0])
        } else {
            widget::button::custom(widget::container(icon).center(Length::Fill))
                .width(Length::Fixed(f32::from(icon_w + 2 * pad.1)))
                .height(Length::Fixed(f32::from(icon_h + 2 * pad.0)))
        }
        .class(cosmic::theme::Button::AppletIcon)
        .on_press_down(Message::TogglePopup);

        let with_tooltip = self.core.applet.applet_tooltip::<Message>(
            button,
            tooltip,
            self.popup.is_some(),
            Message::Surface,
            None,
        );
        // Largura variável: a janela do applet acompanha o tamanho do texto.
        self.core.applet.autosize_window(with_tooltip).into()
    }

    fn view_window(&self, _id: Id) -> Element<'_, Message> {
        // Cabeçalho no estilo do CodexBar: status à esquerda, ações à direita.
        let header: Element<'_, Message> = if self.show_about {
            // Seta e palavra formam um só botão: clicar em qualquer um volta.
            widget::row::with_children(vec![
                widget::button::text("Sobre")
                    .leading_icon(widget::icon::from_name("go-previous-symbolic"))
                    .on_press(Message::ToggleAbout)
                    .into(),
            ])
            .align_y(Alignment::Center)
            .padding([0, MARGIN, 0, 8])
            .into()
        } else {
            widget::row::with_children(vec![
                widget::text::caption(self.status_line())
                    .width(Length::Fill)
                    .into(),
                widget::button::icon(widget::icon::from_name("help-about-symbolic"))
                    .on_press(Message::ToggleAbout)
                    .into(),
                widget::button::icon(widget::icon::from_name("view-refresh-symbolic"))
                    .on_press(Message::Refresh)
                    .into(),
            ])
            .align_y(Alignment::Center)
            .padding([0, 8, 0, MARGIN])
            .into()
        };

        let mut rows = if self.show_about {
            self.about_page()
        } else {
            match self.page {
                Page::Games => self.games_page(),
                Page::Team => self.team_page(),
                Page::Leagues => self.leagues_page(),
            }
        };
        if self.page == Page::Games && !self.show_about {
            if let Some(err) = &self.error {
                rows.push(
                    widget::text::caption(format!(
                        "Sem conexão com a fonte, mostrando o último dado ({err})"
                    ))
                    .class(cosmic::theme::Text::Accent)
                    .into(),
                );
            }
            rows.push(widget::text::caption("Dados: ESPN (público, sem conta)").into());
        }
        let body = widget::container(
            widget::scrollable::vertical(
                widget::container(widget::column::with_children(rows).spacing(16))
                    .padding([0, MARGIN]),
            )
            .height(Length::Shrink),
        )
        .max_height(520.0);

        let mut content = widget::column::with_children(vec![header]);
        if !self.show_about {
            content = content.push(
                widget::container(
                    widget::segmented_control::horizontal(&self.tabs).on_activate(Message::Tab),
                )
                .padding([0, MARGIN]),
            );
        }
        let content = content.push(body).spacing(12).padding([8, 0, 16, 0]);

        self.core.applet.popup_container(content).into()
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch(vec![
            cosmic::iced::time::every(Duration::from_secs(30)).map(|_| Message::Tick),
            self.core()
                .watch_config::<Config>(APP_ID)
                .map(|update| Message::UpdateConfig(update.config)),
        ])
    }

    fn update(&mut self, message: Message) -> Task<cosmic::Action<Message>> {
        match message {
            Message::Tick => {
                let wait = if self.error.is_some() {
                    // Sem rede: tentar de novo com mais calma.
                    Duration::from_secs(120)
                } else {
                    model::refresh_interval(&self.matches, &self.config)
                };
                if self.last_attempt.is_none_or(|t| t.elapsed() >= wait) {
                    return self.start_refresh();
                }
            }
            Message::Refresh => return self.start_refresh(),
            Message::Refreshed(generation, res) => {
                if generation != self.generation {
                    return Task::none();
                }
                self.loading = false;
                match res {
                    Ok(matches) => {
                        self.matches = matches;
                        self.updated = Some(Utc::now());
                        self.error = None;
                        MatchCache {
                            updated: self.updated,
                            matches: self.matches.clone(),
                        }
                        .save();
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Message::UpdateConfig(config) => {
                if config != self.config {
                    self.config = config;
                    return self.force_refresh();
                }
            }
            Message::Tab(entity) => {
                self.tabs.activate(entity);
                if let Some(page) = self.tabs.data::<Page>(entity) {
                    self.page = *page;
                }
                if self.page == Page::Team {
                    return self.load_teams();
                }
            }
            Message::TeamQuery(q) => self.team_query = q,
            Message::LeagueQuery(q) => self.league_query = q,
            Message::ToggleTeam(team) => {
                if self.config.is_fav_team(&team.id) {
                    self.config.teams.retain(|t| t.id != team.id);
                } else {
                    self.config.teams.push(team);
                }
                self.save_config();
                return self.force_refresh();
            }
            Message::RemoveTeam(id) => {
                self.config.teams.retain(|t| t.id != id);
                self.save_config();
                return self.force_refresh();
            }
            Message::ToggleLeague(slug, on) => {
                self.config.leagues.retain(|s| *s != slug);
                if on {
                    self.config.leagues.push(slug);
                    // manter na ordem do catálogo
                    self.config.leagues.sort_by_key(|s| {
                        espn::LEAGUES
                            .iter()
                            .position(|l| l.slug == s)
                            .unwrap_or(usize::MAX)
                    });
                }
                self.save_config();
                return self.force_refresh();
            }
            Message::TeamsLoaded(res) => {
                self.teams_loading = false;
                match res {
                    Ok(teams) => {
                        self.teams = TeamCache {
                            updated: Some(Utc::now()),
                            teams,
                        };
                        self.teams.save();
                    }
                    Err(e) => self.teams_error = Some(e),
                }
            }
            Message::Surface(a) => {
                return cosmic::task::message(cosmic::Action::Surface(a));
            }
            Message::TogglePopup => {
                return if let Some(p) = self.popup.take() {
                    self.show_about = false;
                    destroy_popup(p)
                } else {
                    let new_id = Id::unique();
                    self.popup.replace(new_id);
                    let mut popup_settings = self.core.applet.get_popup_settings(
                        self.core.main_window_id().unwrap(),
                        new_id,
                        None,
                        None,
                        None,
                    );
                    popup_settings.positioner.size_limits = Limits::NONE
                        .max_width(388.0)
                        .min_width(316.0)
                        .min_height(200.0)
                        .max_height(760.0);
                    // Abrir pela ação de superfície do libcosmic (e não pelo get_popup do
                    // iced): assim o libcosmic sabe que é um pop-up e pede ao compositor
                    // o fundo com vidro fosco, igual aos outros applets.
                    let open = cosmic::surface::surface_task(cosmic::surface::action::app_popup(
                        |_: &Self| LiveSettings::default(),
                        move |_: &mut Self| popup_settings.clone(),
                        None,
                    ));
                    // Abrir o pop-up também dispara atualização se o dado estiver velho.
                    let stale = self
                        .last_attempt
                        .is_none_or(|t| t.elapsed() > Duration::from_secs(60));
                    let refresh = if stale {
                        self.start_refresh()
                    } else {
                        Task::none()
                    };
                    Task::batch([open, refresh])
                };
            }
            Message::ToggleAbout => self.show_about = !self.show_about,
            Message::OpenUrl(url) => {
                // xdg-open também funciona dentro do Flatpak (via portal).
                if let Err(err) = std::process::Command::new("xdg-open").arg(url).spawn() {
                    eprintln!("não foi possível abrir {url}: {err}");
                }
                if let Some(p) = self.popup.take() {
                    return destroy_popup(p);
                }
            }
            Message::PopupClosed(id) => {
                if self.popup.as_ref() == Some(&id) {
                    self.popup = None;
                    self.show_about = false;
                }
            }
        }
        Task::none()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}
