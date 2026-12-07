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

- GitHub (`api.github.com`, `github.com`), to check for and download updates
- the services that your widgets are set to show, for example Open-Meteo for the weather, the news feeds you add, and the addresses a ping widget measures
