use serenity::all::{
    ChannelId, ChannelType, CommandDataOptionValue, CommandInteraction, CommandOptionType,
    Context, CreateCommand, CreateCommandOption, CreateInteractionResponse,
    CreateInteractionResponseMessage, EditInteractionResponse, GetMessages, MessageId,
};
use serenity::futures::StreamExt;

fn is_owner(invoker: u64) -> bool {
    std::env::var("OWNER_ID")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        == Some(invoker)
}

pub fn register() -> CreateCommand {
    CreateCommand::new("purge")
        .description("Only Bryson can do this command :-)")
        .add_option(
            CreateCommandOption::new(CommandOptionType::SubCommand, "amount", "Delete the last N messages in this channel")
                .add_sub_option(
                    CreateCommandOption::new(CommandOptionType::Integer, "amount", "How many messages")
                        .required(true)
                        .min_int_value(1)
                        .max_int_value(100),
                ),
        )
        .add_option(
            CreateCommandOption::new(CommandOptionType::SubCommand, "substring", "Delete messages containing a substring")
                .add_sub_option(
                    CreateCommandOption::new(CommandOptionType::String, "substring", "Text to match")
                        .required(true)
                        .min_length(1),
                )
                .add_sub_option(CreateCommandOption::new(
                    CommandOptionType::Boolean,
                    "all_channels",
                    "Search every channel instead of just this one (default: false)",
                )),
        )
}

async fn delete_batch(ctx: &Context, channel: ChannelId, ids: &[MessageId]) -> usize {
    if channel.delete_messages(&ctx.http, ids).await.is_ok() {
        return ids.len();
    }
    let mut deleted = 0;
    for id in ids {
        if channel.delete_message(&ctx.http, *id).await.is_ok() {
            deleted += 1;
        }
    }
    deleted
}

async fn purge_amount(ctx: &Context, channel: ChannelId, amount: i64) -> Result<usize, String> {
    let messages = channel
        .messages(&ctx.http, GetMessages::new().limit(amount as u8))
        .await
        .map_err(|e| e.to_string())?;

    let ids: Vec<MessageId> = messages.iter().map(|m| m.id).collect();
    if ids.is_empty() {
        return Ok(0);
    }
    Ok(delete_batch(ctx, channel, &ids).await)
}

async fn purge_substring_in_channel(ctx: &Context, channel: ChannelId, substring: &str) -> usize {
    let matches: Vec<MessageId> = channel
        .messages_iter(&ctx.http)
        .filter_map(|r| async { r.ok() })
        .filter(|m| std::future::ready(m.content.contains(substring)))
        .map(|m| m.id)
        .collect()
        .await;

    let mut deleted = 0;
    for batch in matches.chunks(100) {
        deleted += delete_batch(ctx, channel, batch).await;
    }
    deleted
}

async fn purge_substring(ctx: &Context, command: &CommandInteraction, substring: &str, all_channels: bool) -> Result<usize, String> {
    if !all_channels {
        return Ok(purge_substring_in_channel(ctx, command.channel_id, substring).await);
    }

    let guild_id = command.guild_id.ok_or("This command only works in a server.")?;
    let channels = guild_id.channels(&ctx.http).await.map_err(|e| e.to_string())?;

    let mut total = 0;
    for (id, channel) in channels {
        if matches!(channel.kind, ChannelType::Text | ChannelType::News) {
            total += purge_substring_in_channel(ctx, id, substring).await;
        }
    }
    Ok(total)
}

pub async fn run(ctx: &Context, command: &CommandInteraction) {
    if !is_owner(command.user.id.get()) {
        let _ = command
            .create_response(
                &ctx.http,
                CreateInteractionResponse::Message(
                    CreateInteractionResponseMessage::new().content("Only the bot owner can run this command."),
                ),
            )
            .await;
        return;
    }

    let _ = command.defer(&ctx.http).await;

    let Some(sub) = command.data.options.first() else {
        return;
    };

    let content = match (sub.name.as_str(), &sub.value) {
        ("amount", CommandDataOptionValue::SubCommand(opts)) => {
            let amount = opts.first().and_then(|o| o.value.as_i64()).unwrap_or(0);
            match purge_amount(ctx, command.channel_id, amount).await {
                Ok(n) => format!("Deleted {n} message(s)."),
                Err(e) => format!("Purge failed: {e}"),
            }
        }
        ("substring", CommandDataOptionValue::SubCommand(opts)) => {
            let substring = opts.iter().find(|o| o.name == "substring").and_then(|o| o.value.as_str()).unwrap_or("");
            let all_channels = opts.iter().find(|o| o.name == "all_channels").and_then(|o| o.value.as_bool()).unwrap_or(false);
            match purge_substring(ctx, command, substring, all_channels).await {
                Ok(n) => format!("Deleted {n} message(s) containing `{substring}`."),
                Err(e) => format!("Purge failed: {e}"),
            }
        }
        _ => "Unknown subcommand.".to_string(),
    };

    let _ = command.edit_response(&ctx.http, EditInteractionResponse::new().content(content)).await;
}
