# ADR-0009: Network access for modules

Status: Proposed.

## Context

A module's frame has no network at all (ADR-0007). Many useful modules need some. The manifest already lists exact host names with `network.fetch` (ADR-0002), and the user sees them before installing.

## Decision

1. **`qne.fetch(url, { method, headers, body })`**, a call of the module interface (ADR-0008). It resolves to a browser `Response`. Rust makes the request; the frame stays without a network.
2. **Only HTTPS, on the standard port, to a host in the manifest.** The match is exact, without subdomains.
3. **Only public addresses.** Rust looks the host up, drops addresses of the user's own network and computer, and connects to the very addresses it checked. Otherwise the owner of a listed host could point it at the user's router. Devices that have a public address, as with IPv6, cannot be told apart; they could only be sent a TLS greeting, since they have no certificate for the host.
4. **Redirects are not followed.** The module gets the answer and may call again, which is checked again.
5. **Nothing about the user is added.** No cookies are kept or handed over, and the user agent is only `Qne`. A module cannot set headers that say who asks or how the connection works, such as `Host`, `Cookie` or `Origin`.
6. **Limits:** four requests at once for all of Qne, 30 seconds each including the wait for a turn, 1 MB per answer, 64 KB per request. Closing the module ends its requests.

A failed call has the code `denied` (host or address form not allowed), `invalid` (address, method or header), `too-long` or `failed`. The module is not told why a request failed, because that could describe the user's network.

HTTP is done by `reqwest`, which the specification names, with `rustls`. It trusts Mozilla's list of authorities, which is part of Qne, and those in Windows, which a company or a virus scanner may have added.

## Alternatives

- **Opening the frame's CSP for the listed hosts:** the browser would send cookies of its own, follow redirects, and reach private addresses, and the dead proxy of ADR-0007 would have to go.
- **Windows' own TLS**, also through `rustls-platform-verifier`: to check a certificate, Windows fetches the address that the certificate names for its issuer. A listed host could thereby make Windows send a GET request to any address, also on the user's network. A test shows this.

## Consequences

- A module with this permission can send whatever it knows to its hosts at any time, without a click. That is what the permission means. Today a module knows only what the user enters in it, the theme and the language.
- The hosts learn the user's IP address, as with any website.
- Revoked certificates are not recognised, and servers that leave out an intermediate certificate do not work, because both would need such a fetch. Mozilla's list is only as new as Qne, and an authority on it stays trusted even if Windows or the user has distrusted it.
- System proxies are not used, because a proxy would look the host up itself, past the check. Networks that allow only a proxy do not work yet.
- Text only. Bytes that are not UTF-8 are replaced.
- Requests are not shown to the user yet.

## Reversal

Without the call, modules answer `unknown` again. Nothing is stored.
