pub mod aur_check;
pub mod compile;
pub mod cleanse;
pub mod purge;
pub mod source_code;

use serenity::all::{CommandInteraction, Context, CreateCommand};

pub fn register_commands() -> Vec<CreateCommand> {
    vec![aur_check::register(), cleanse::register(), purge::register(), source_code::register()]
}

pub async fn dispatch(ctx: &Context, command: &CommandInteraction) {
    match command.data.name.as_str() {
        "aur-check" => aur_check::run(ctx, command).await,
        "cleanse" => cleanse::run(ctx, command).await,
        "purge" => purge::run(ctx, command).await,
        "source-code" => source_code::run(ctx, command).await,
        _ => {}
    }
}