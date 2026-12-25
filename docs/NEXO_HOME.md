# Nexo Home: always there, reachable from anywhere

Three parts, each optional:

1. **A computer that stays on for you**: your own Mac or PC, or a small server.
2. **Your phone** as the way to send it tasks, follow long goals and say yes or no: the Android app (private), or Telegram (easiest).
3. **A relay**, so the phone finds the computer from anywhere without opening your network.

## 1a. A spare Mac or PC

Install Nexonic AI and turn on *Settings › Phone › Nexo Home: always ready*. The computer then does not fall asleep (the screen may go dark), opens Nexonic AI at login and keeps the permissions you chose after a restart.

## 1b. A server without a screen (Linux)

Install the `.deb` package and a virtual display (the browser Nexo uses needs one):

```sh
sudo apt install ./Nexonic.AI_*_amd64.deb xvfb
sudo useradd -m nexo && sudo -iu nexo
xvfb-run -a nexonic-ai-desktop --home-setup   # brain, permissions, relay, Telegram
xvfb-run -a nexonic-ai-desktop --home         # shows the code for your phone
```

Then let it start by itself: copy [`scripts/nexo-home.service`](../scripts/nexo-home.service) to `/etc/systemd/system/` and run `sudo systemctl enable --now nexo-home`. The pairing code is in `journalctl -u nexo-home`. To pair another phone later, stop the service and start it once by hand with `--home --pair`.

Good to know:

- Give Nexo its own user, as above. It can read and change files only in that user's home folder, and only if you allowed files in the setup.
- Everything that changes, sends or buys something waits for your yes on the phone.
- A server has no key store, so the keys are files only that user can read (`.nx-vault` in the app's data folder). Encrypt the disk if others can reach the machine.

## 2. The phone

On the computer: *Settings › Phone › Pair a phone* (a server prints the code itself). In the Android app: *Settings › Send tasks to my computer*, then enter the address and the code. The code is valid once, for a short time and five tries.

### Or Telegram, without a relay

1. In Telegram, open @BotFather, send `/newbot` and pick a name. It gives you a token.
2. Paste the token in *Settings › Phone › Telegram*, or when `--home-setup` asks for it.
3. Open your bot and press Start, or send it the code that is shown (10 minutes, once).

The bot answers only you. Write what you need; steps that change or send something come with two buttons. `/goals`, `/goal <what>`, `/reminders` and `/ideas` work too, and you can write “when a file lands in Documents, tell me what it is”. Your computer asks Telegram for messages, so nothing has to be opened in your network. Telegram itself can read what you write there: use the Android app for private things.

## 3. The relay

The computer keeps one connection open to the relay; the phone sends its messages there. Messages are sealed on the phone and opened on the computer (AES-256-GCM with a key only these two have), so the relay can neither read nor change them, and it stores nothing.

Run it on any small server with a domain name:

```sh
docker build -t nexo-relay crates/relay
docker run -d --restart always -e NEXO_RELAY_KEY='a long password' -p 127.0.0.1:8080:8080 nexo-relay
```

Without Docker: `cargo build --release -p nexonic-relay`, then `PORT=8080 NEXO_RELAY_KEY=… ./target/release/nexonic-relay`.

It needs https in front. With [Caddy](https://caddyserver.com) that is two lines:

```text
relay.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Then enter `https://relay.example.com` and the password in *Settings › Phone › From anywhere*. A phone that is already paired finds the new way by itself the next time it reaches the computer at home.

What the relay can see: that a computer and a phone talk, when, and how much. What it cannot see: any task, answer, name or key.
