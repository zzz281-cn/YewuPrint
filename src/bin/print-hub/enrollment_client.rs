use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Ipp {
        url: String,
    },
    Wsd {
        id: String,
    },
    Usb {
        name: String,
        port: String,
        driver: String,
    },
}

#[derive(Deserialize, Serialize)]
pub struct Ticket {
    pub port: u16,
    pub expires: u64,
    pub target: Target,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Added,
    Canceled,
    Failed,
}

#[derive(Deserialize, Serialize)]
pub struct Completion {
    pub outcome: Outcome,
    pub message: String,
}
