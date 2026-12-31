# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

## What is signed

Only files built from this repository by the [release workflow](.github/workflows/release.yml) on GitHub-hosted runners are signed:

- `breezedesk.exe` and `breezedesk-editor.exe`
- the installer, `Breezedesk-Setup.exe`

Nothing built on a personal computer is signed, and no third-party programs are signed.

## Team roles

- Committers and reviewers: [JoaoVictorCoder](https://github.com/JoaoVictorCoder)
- Approvers: [JoaoVictorCoder](https://github.com/JoaoVictorCoder)

Changes from anyone outside this list go through a reviewed pull request before they reach `main`. Every signing request is approved by hand in SignPath.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

Breezedesk has no telemetry. It only connects to:

- GitHub (`api.github.com`, `github.com`), to check for and download updates. Automatic updates can be turned off in the tray menu.
- the services that your widgets are set to show. The weather widget uses [Open-Meteo](https://open-meteo.com/en/terms), the news widget the feeds you choose, the currency widget from the gallery [Frankfurter](https://frankfurter.dev) and [CoinGecko](https://www.coingecko.com/en/privacy), and a ping widget the address it measures. Remove or disable a widget to stop its connections.
