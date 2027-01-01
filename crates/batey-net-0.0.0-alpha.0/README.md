# batey-net

**The way to the network a program lends its providers.** A provider says what it wants to ask and never how it gets there: the
program that holds it decides the proxy, the certificates and the route, and one configuration serves every provider it loads.

- **A request** (`http`, `egress`): the request, the reply and the words of a failure, and the kind `egress` a provider sends them
  through. Plain data, the same in every language, and nothing here needs a socket: it builds for a browser too.
- **A route** (`route`): the kind `network_route`, one way out of this computer, with settings of its own.
- **`Network`** (`network`, feature `client`): the system's proxy (PAC and WPAD included), proxy login, the operating system's
  certificate verifier and client certificates, unless a setting says otherwise. A value: nothing is kept for the process.
- **Sending** (`client`, `exchange`, feature `client`): one request through a `Network`, whole or as it is written and read.
- **The built-in routes** (`routes`, feature `routes`): the system's, direct, a proxy the person types, a PAC script.

| Feature | Default | What |
| --- | --- | --- |
| `client` | off | `Network`, `client` and `exchange`, over `coqui-syshttp` and `ureq` |
| `routes` | off | the built-in routes and their forms |
| `pac` | off | PAC scripts and WPAD on macOS and Unix |
| `negotiate` | off | Negotiate and NTLM login to a proxy |
| `pkcs11` | off | client certificates on PKCS #11 tokens |
