# Security policy

## Reporting a vulnerability

Please do not open a public issue. Use **Security → Report a vulnerability** on the
[GitHub repository](https://github.com/Azmi580/sysblackbox/security); only the maintainer can see it.

Include the version, your Ubuntu release, and the steps to reproduce. This is a small project maintained in spare
time, so there is no guaranteed response time.

## Supported versions

Only the latest release receives fixes.

## Scope

Most useful to know about:

- Anything that lets another local user read the history or measurements
- Ways to make the app terminate a process the user did not choose
- Problems in `sysblackbox-watt`, the only part with an extra privilege
- Personal data appearing in the system report or the history

The security rules the code must follow are in [docs/GUVENLIK.md](docs/GUVENLIK.md) (Turkish).
