# Security policy

DCS Display Mapper writes DCS configuration files and restores bindings backups, so security reports are taken seriously.

## Reporting a vulnerability

Please **do not open a public issue**. Use GitHub's private reporting instead: *Security* tab → *Report a vulnerability* on this repository. If that is not available, send a private message to the maintainer on the [Discord server](https://discord.gg/DM8kzF3gJE).

Include the version (Help → About), what you did, and a sample file if one is involved. You should get an answer within a week.

## Scope

In scope: anything that lets a file opened or imported in DDM (bindings backup `.zip`, layout `.ddmconfig`, DCS `.lua` files) write outside the DCS `Saved Games` folder, run code, or crash the app; and any write that is not backed up first.

## Supported versions

Only the latest release receives fixes.
