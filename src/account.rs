//! Accounts: sign in with a username and password, or with Discord. Both end the same way,
//! with a session token the server recognises. The token is kept on this device.

use crate::ai::SERVER;
use crate::platform;
use eframe::egui;
use serde_json::{json, Value};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Account {
    pub token: String,
    pub name: String,
}

enum Reply {
    Login(Result<Account, String>),
    Check(Result<bool, String>),
    Discord(Result<Option<Account>, String>),
}

/// What the app should do after a tick.
pub enum Event {
    SignedIn,
    /// The server no longer knows this session.
    Expired,
}

struct DiscordWait {
    state: String,
    last: Instant,
}

#[derive(Default)]
pub struct Auth {
    pub account: Option<Account>,
    /// Chose to use the app without an account.
    pub guest: bool,
    pub register: bool,
    pub name: String,
    pub password: String,
    pub busy: bool,
    pub error: String,
    discord: Option<DiscordWait>,
    login: Option<Receiver<Reply>>,
    check: Option<Receiver<Reply>>,
    poll: Option<Receiver<Reply>>,
}

fn asked(path: &str, body: Value) -> Result<Value, String> {
    // "soft" asks the server to answer 200 even for a refusal, so the reason reaches us.
    let mut body = body;
    body["soft"] = json!(true);
    let text = platform::post_json(&format!("{SERVER}{path}"), &body.to_string())
        .map_err(|_| "Could not reach the server. Check your connection.".to_string())?;
    serde_json::from_str(&text).map_err(|_| "The server sent something unexpected.".to_string())
}

fn account_of(v: &Value) -> Result<Account, String> {
    if let Some(e) = v["error"].as_str() {
        return Err(e.to_string());
    }
    match (v["token"].as_str(), v["name"].as_str()) {
        (Some(token), Some(name)) => Ok(Account { token: token.into(), name: name.into() }),
        _ => Err("The server sent something unexpected.".into()),
    }
}

impl Auth {
    pub fn new(token: String, name: String, guest: bool) -> Auth {
        let account = (!token.is_empty() && !name.is_empty()).then_some(Account { token, name });
        Auth { account, guest, ..Default::default() }
    }

    /// Does the signed-in session still work? Called once at start-up.
    pub fn verify(&mut self, ctx: &egui::Context) {
        let Some(account) = self.account.clone() else { return };
        let (send, receive) = mpsc::channel();
        self.check = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let reply = asked("/auth/me", json!({ "token": account.token }));
            // A network failure isn't a reason to sign anyone out.
            let _ = send.send(Reply::Check(reply.map(|v| v["error"].is_null())));
            ctx.request_repaint();
        });
    }

    pub fn submit(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        let (name, password) = (self.name.trim().to_string(), self.password.clone());
        if name.len() < 3 || password.len() < 8 {
            self.error = "Usernames are 3 to 20 letters, numbers or underscores. Passwords are 8 or more characters.".into();
            return;
        }
        self.busy = true;
        self.error.clear();
        let path = if self.register { "/auth/register" } else { "/auth/login" };
        let (send, receive) = mpsc::channel();
        self.login = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let reply = asked(path, json!({ "name": name, "password": password })).and_then(|v| account_of(&v));
            let _ = send.send(Reply::Login(reply));
            ctx.request_repaint();
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn random_state() -> Option<String> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).ok()?;
        Some(bytes.iter().map(|b| b"abcdefghijklmnopqrstuvwxyz0123456789"[*b as usize % 36] as char).collect())
    }

    #[cfg(target_arch = "wasm32")]
    fn random_state() -> Option<String> {
        None
    }

    pub fn discord_available() -> bool {
        !cfg!(target_arch = "wasm32")
    }

    pub fn waiting_for_discord(&self) -> bool {
        self.discord.is_some()
    }

    /// Opens Discord in the browser. The app then polls until the server has the result.
    pub fn start_discord(&mut self, ctx: &egui::Context) {
        let Some(state) = Self::random_state() else {
            self.error = "Discord sign-in isn't available here.".into();
            return;
        };
        self.error.clear();
        platform::open_link(ctx, &format!("{SERVER}/auth/discord/start?state={state}"));
        self.discord = Some(DiscordWait { state, last: Instant::now() });
    }

    pub fn cancel_discord(&mut self) {
        self.discord = None;
        self.poll = None;
    }

    pub fn sign_out(&mut self) {
        if let Some(account) = self.account.take() {
            std::thread::spawn(move || {
                let _ = asked("/auth/logout", json!({ "token": account.token }));
            });
        }
        self.password.clear();
        self.guest = false;
    }

    /// Call every frame. Returns something when the signed-in state changed.
    pub fn tick(&mut self, ctx: &egui::Context) -> Option<Event> {
        let mut event = None;
        for slot in [0, 1, 2] {
            let rx = match slot {
                0 => &self.login,
                1 => &self.check,
                _ => &self.poll,
            };
            let Some(Ok(reply)) = rx.as_ref().map(|r| r.try_recv().map_err(|e| e)) else { continue };
            match slot {
                0 => self.login = None,
                1 => self.check = None,
                _ => self.poll = None,
            }
            match reply {
                Reply::Login(Ok(account)) => {
                    self.busy = false;
                    self.password.clear();
                    self.account = Some(account);
                    event = Some(Event::SignedIn);
                }
                Reply::Login(Err(e)) => {
                    self.busy = false;
                    self.error = e;
                }
                Reply::Check(Ok(false)) => {
                    self.account = None;
                    event = Some(Event::Expired);
                }
                Reply::Check(_) => {}
                Reply::Discord(Ok(Some(account))) => {
                    self.discord = None;
                    self.account = Some(account);
                    event = Some(Event::SignedIn);
                }
                Reply::Discord(Ok(None)) => {}
                Reply::Discord(Err(e)) => {
                    self.discord = None;
                    self.error = e;
                }
            }
        }
        if let Some(wait) = &mut self.discord {
            if wait.last.elapsed() > Duration::from_secs(600) {
                self.discord = None;
                self.error = "Discord sign-in took too long. Try again.".into();
            } else if self.poll.is_none() && wait.last.elapsed() > Duration::from_secs(2) {
                wait.last = Instant::now();
                let (send, receive) = mpsc::channel();
                self.poll = Some(receive);
                let (state, ctx) = (wait.state.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let reply = asked("/auth/discord/poll", json!({ "state": state })).map(|v| {
                        if v["pending"].as_bool() == Some(true) {
                            return Ok(None);
                        }
                        account_of(&v).map(Some)
                    });
                    let _ = send.send(Reply::Discord(reply.and_then(|r| r)));
                    ctx.request_repaint();
                });
            }
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        event
    }
}
