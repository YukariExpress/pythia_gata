# Pythia Gata the oracle cat

## Description

Pythia Gata is a Telegram inline bot in Rust. It gives the same answers as
[pgb](https://github.com/YukariExpress/pgb) and
[pgb.js](https://github.com/YukariExpress/pgb.js).

Type `@your_bot <question>` in any chat to get two results:

- **求签 / Divination**: draws 吉 or 凶 with an intensity from 极小 to 极大, or
  尚可.
- **Pia**: a cat (7/8) or a dog (1/8) slaps the query.

The same user, question, and 30-minute window always give the same results.

## Usage

The bot reads these environment variables:

- `HOST`: the address the bot listens on (default: `0.0.0.0`).
- `PORT`: the port the bot listens on (default: `8080`).
- `SECRET_TOKEN`: the secret token of the webhook (required).

```sh
SECRET_TOKEN=a-random-secret cargo run --release
```

The bot serves plain HTTP. Run it behind a reverse proxy that handles HTTPS.

Register the webhook with the same secret token. Set `TOKEN` to the bot token
in your shell:

```sh
curl "https://api.telegram.org/bot${TOKEN}/setWebhook" \
  -d url="https://<your-host>/" \
  -d secret_token="${SECRET_TOKEN}" \
  -d allowed_updates='["inline_query"]'
```

Enable inline mode for the bot through @BotFather (`/setinline`).

## License

[GNU General Public License, version 3](http://www.gnu.org/licenses/gpl-3.0.html)
