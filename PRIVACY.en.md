# Privacy

[Deutsch](PRIVACY.md) · **English**

HoboKit is the Hobo Security edition of VerseKit. You can use its local features without an account. HoboKit does not send usage telemetry.

## Local data

HoboKit reads Star Citizen logs, control files and game data for features such as blueprints, contracts and statistics. It uses the RSI handle and account number found in the logs to associate local data with the right player. Game files such as controls and `user.cfg` may be edited by the corresponding features.

The data folder defaults to `VerseKit` in your Documents. You can change it under Settings › Game & data › Installation & paths. It holds your settings, collection, contracts, statistics, inventory, hangar, local diagnostics and saved scanner images. Test channels have their own data area. Backups and update preparation files are stored locally. HoboKit uses small pointer and lock files outside the data folder. If you enable autostart, it also keeps an entry in your system's startup settings.

The Windows overlay uses Raw Input to match key presses to its shortcuts. It keeps the currently held keys in memory and does not record what you type. Screen features such as the signature scanner and refinery reader read the game window when those features are active and the game is in the foreground. Any saved images stay in the data folder.

When enabled, game telemetry is read from the game on the same computer. Flight and account information kept by HoboKit is stored locally in `telemetriebuch.json`. A game telemetry passphrase is stored in the system's credential store. The Stream Deck and Touch Portal plugins communicate with HoboKit over the loopback interface on the same computer.

## Downloads and organization

HoboKit checks for updates from the fork's GitHub Releases. After you confirm an update, it downloads the signed release from GitHub's release download service. These requests carry the usual connection information, including your IP address.

The optional Hobo Security connection uses the organization's HTTPS server. The server issues access after you approve the connection. When you use an organization feature, HoboKit can fetch shared inventory, blueprints and orders. Sharing your inventory or blueprints sends the data shown for that action to the organization. The connection credentials stay in your user profile and are excluded from backups and bug reports.

Party telemetry reports active quantum travel without a destination or coordinates. Sharing the current location name is a separate setting.

In a party, HoboKit sends worn equipment classes from Game.log to the party server only while on foot, with telemetry sharing enabled and separate consent. Consent applies only to the current session. Log lines and item IDs are excluded.

## Public bug reports

The report form shows everything that is sent: your title, description and expected result, the HoboKit version, platform and app language, and diagnostics. The diagnostics cover the system and game environment, installation state, settings that differ from the defaults, connected devices, recent program steps, errors and crashes. HoboKit redacts known names, paths and credentials and leaves out your reporter name. It attaches no files or screenshots. HoboKit sends the report to the Hobo Security relay only when you select "Send". Anyone can read the published report, so check it for personal information first.

The optional session journal keeps up to 8,192 event groups from the last 30 minutes in memory. A group can hold up to 20 identical consecutive polls. A preview is a separate snapshot that expires 30 minutes after creation. It records error codes, temporary party numbers, connection status, expiry and whether FPS, health and location fields are present. It omits names, exact locations, health values, chat, paths and credentials. Preview a time range and check the box to include that snapshot in the public diagnostics. Uncheck it to remove the journal before sending. Closing the app discards the in-memory journal.

The relay at `https://orga.hobosec.space/api/hobokit/v1/issues` submits the report through a GitHub App to the public [roadracer/VerseKit issues](https://github.com/roadracer/VerseKit/issues). It returns the issue number to HoboKit. You can send a report directly from HoboKit without a GitHub login.

The relay uses your IPv4 address or IPv6 /64 network to limit abuse. Its database stores keyed fingerprints of the address or network and report content, a submission timestamp, and the publication state and issue number if available. The database does not store raw addresses or descriptions. Entries at least 24 hours old are deleted when another report is processed. This expiry applies to the relay database. The issue stays public on GitHub until it is removed there.

## Contact

For help or privacy questions, use the [Hobo Security Discord](https://discord.gg/K8ECyhf4). Report security issues privately through the [repository security advisory form](https://github.com/roadracer/VerseKit/security/advisories/new).
