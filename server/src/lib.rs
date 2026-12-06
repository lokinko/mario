macro_rules! dto {
    ($($(#[$m:meta])* $v:vis struct $n:ident { $($(#[$fm:meta])* $fv:vis $f:ident: $t:ty),* $(,)? })*) => {
        $(#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)] #[serde(rename_all = "camelCase")] $(#[$m])* $v struct $n { $($(#[$fm])* $fv $f: $t,)* })*
    };
}
macro_rules! sdto {
    ($($(#[$m:meta])* $v:vis struct $n:ident { $($(#[$fm:meta])* $fv:vis $f:ident: $t:ty),* $(,)? })*) => {
        $(#[derive(Debug, Clone, serde::Serialize)] #[serde(rename_all = "camelCase")] $(#[$m])* $v struct $n { $($(#[$fm])* $fv $f: $t,)* })*
    };
}
macro_rules! ce {
    ($($(#[$m:meta])* $v:vis enum $n:ident { $($(#[$vm:meta])* $var:ident),* $(,)? })*) => {
        $(#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)] #[serde(rename_all = "camelCase")] $(#[$m])* $v enum $n { $($(#[$vm])* $var,)* })*
    };
}
macro_rules! se {
    ($($(#[$m:meta])* $v:vis enum $n:ident { $($(#[$vm:meta])* $var:ident),* $(,)? })*) => {
        $(#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)] #[serde(rename_all = "snake_case")] $(#[$m])* $v enum $n { $($(#[$vm])* $var,)* })*
    };
}
macro_rules! ke {
    ($($(#[$m:meta])* $v:vis enum $n:ident { $($(#[$vm:meta])* $var:ident),* $(,)? })*) => {
        $(#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)] #[serde(rename_all = "kebab-case")] $(#[$m])* $v enum $n { $($(#[$vm])* $var,)* })*
    };
}
macro_rules! str_enum {
    ($(#[$m:meta])* $v:vis enum $n:ident { $($var:ident => $s:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
        #[serde(rename_all = "camelCase")]
        $(#[$m])*
        $v enum $n { $($var),+ }
        impl $n {
            pub fn as_str(self) -> &'static str { match self { $(Self::$var => $s),+ } }
            pub fn parse(v: &str) -> Option<Self> { match v { $($s => Some(Self::$var),)+ _ => None } }
        }
    };
}
macro_rules! ddto {
    ($($(#[$m:meta])* $v:vis struct $n:ident { $($(#[$fm:meta])* $fv:vis $f:ident: $t:ty),* $(,)? })*) => {
        $(#[derive(Debug, Clone, Default, serde::Deserialize)] $(#[$m])* $v struct $n { $($(#[$fm])* $fv $f: $t,)* })*
    };
}
macro_rules! st {
    ($($(#[$m:meta])* $v:vis struct $n:ident $(<$($lt:lifetime),* $(,)? $($gp:ident),*>)? { $($(#[$fm:meta])* $fv:vis $f:ident: $t:ty),* $(,)? })*) => {
        $($(#[$m])* $v struct $n $(<$($lt,)* $($gp),*>)? { $($(#[$fm])* $fv $f: $t,)* })*
    };
}
macro_rules! en {
    ($($(#[$m:meta])* $v:vis enum $n:ident { $($body:tt)* })*) => {
        $($(#[$m])* $v enum $n { $($body)* })*
    };
}
macro_rules! reject {
    ($cond:expr, $var:ident, $msg:expr $(,)?) => {
        if $cond {
            return Err(crate::AppError::$var(($msg).into()));
        }
    };
    ($cond:expr, $msg:expr $(,)?) => {
        if $cond {
            return Err(crate::AppError::Validation(($msg).into()));
        }
    };
}
macro_rules! fwd {
    ($target:ident; $(fn $m:ident(&self $(, $a:ident: $t:ty)*) -> $r:ty;)*) => {
        $(fn $m(&self $(, $a: $t)*) -> $r { $target::$m(self $(, $a)*) })*
    };
}
macro_rules! handlers {
    ($($fn_name:ident($($params:tt)*) -> $ret:ty => $body:expr;)*) => {
        $(async fn $fn_name($($params)*) -> crate::AppResult<axum::Json<$ret>> { Ok(axum::Json($body)) })*
    };
}
mod accounts;
mod agent;
mod ai;
mod application;
mod attachments;
mod authentication;
mod chatgpt_auth;
mod codex_bridge_worker;
mod composition;
mod context;
#[cfg(test)]
mod contract_tests;
mod db;
mod error;
mod evidence;
mod hosted;
mod http;
mod market_data;
mod models;
mod openai_login;
#[cfg(test)]
mod performance_tests;
mod planning;
mod ports;
mod risk;
mod runtime;
mod secrets;
mod storage;
mod streaming;
mod valuation;
pub use error::{AppError, AppResult};
pub use runtime::run_from_env;
