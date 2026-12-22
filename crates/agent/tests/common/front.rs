//! The server behind something that goes wrong: a proxy, a bad line.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use axum::{extract::Request, http::StatusCode, response::IntoResponse};
use spielstand_agent::client::Client;

use super::{Pc, Server};

/// What happens to the requests meant.
#[derive(Clone, Copy, Debug)]
pub enum Fault {
    Answers(u16),
    /// Takes the request and never answers.
    Silent,
}

/// The server under another address, where a request to `path` meets `fault` while `on`.
pub struct Front {
    pub url: String,
    pub on: Arc<AtomicBool>,
}

impl Front {
    pub async fn of(s: &Server, path: &'static str, fault: Fault) -> Self {
        let on = Arc::new(AtomicBool::new(true));
        let is_on = on.clone();
        let layer = move |request: Request, next: axum::middleware::Next| {
            let meets = request.uri().path() == path && is_on.load(Ordering::SeqCst);
            async move {
                match fault {
                    Fault::Answers(status) if meets => StatusCode::from_u16(status).unwrap().into_response(),
                    Fault::Silent if meets => std::future::pending().await,
                    _ => next.run(request).await,
                }
            }
        };
        let app = spielstand_server::router(s.state.clone()).layer(axum::middleware::from_fn(layer));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(axum::serve(listener, app).into_future());
        Self { url, on }
    }

    /// `pc` reaches the server only through here.
    pub fn between(&self, pc: &mut Pc) {
        pc.agent.client = Client::new(&self.url, pc.agent.client.token());
    }

    pub fn repair(&self) {
        self.on.store(false, Ordering::SeqCst);
    }
}
