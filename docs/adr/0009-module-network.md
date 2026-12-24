# ADR-0009: Network access for modules

Status: Accepted. Accepted by the owner on 2026-12-24, with the risks documented here and these conditions:

- The interface for taking the permission away and for the access history is recorded in [WP-05](../work-packages/WP-05.md).
- Neither is offered as a finished feature until the user's choice is stored.
- The limits of revocation and trust stay documented, see "Which servers are trusted" and "Risks accepted with this decision".
- **This does not approve the public distribution of third-party community modules.** That, like releases and other security decisions, needs its own decision.

## Context

A module's frame has no network at all (ADR-0007). Many useful modules need some. The manifest already lists exact host names with `network.fetch` (ADR-0002).

## Decision

`qne.fetch(url, { method, headers, body })` is a call of the module interface (ADR-0008) and resolves to a browser `Response`. Rust makes the request; the frame stays without a network. HTTP is done by `reqwest`, which the specification names, and TLS by `rustls`.

A failed call has the code `denied` (address not allowed, permission taken away, or module closed), `invalid` (address, method or header), `busy` (too many requests waiting), `too-long` or `failed`. The module is not told why a request failed, because that could describe the user's network.

## Security controls in place

**Where a module can connect**

- Only HTTPS, on the standard port, to a host in its manifest. The match is exact, without subdomains.
- Rust looks the host up, drops private and special addresses, and connects to the very addresses it checked. So the owner of a host cannot point it at a private address, such as that of most routers, or at a program that listens only on this computer. Public addresses in the user's own network are listed under the accepted risks.
- Redirects are not followed. The module gets the answer and may call again, which is checked again. System proxies are not used, because a proxy would look the host up itself.

**What is sent**

- No cookies are kept or handed over, and the user agent is only `Qne`. A module cannot set headers that say who asks or how the connection works, such as `Host`, `Cookie` or `Origin`.
- Every request has a connection and a TLS session of its own, which end with it. Two modules never share one, and a session is never resumed, because that would skip the check of the certificate.

**How long the permission lasts**

- Identity, manifest and permission are read in one step for each request, and the request is bound to them. It ends, and its connection closes, when the module is closed, the window's page is reloaded, the catalog withdraws the module, or the permission is taken away.
- That binding is never renewed. A request from before does not come back when the module is opened again or the permission is given back.
- What a server has already received cannot be taken back.

**How much a module can use**

| Limit | One module | All modules |
|---|---|---|
| Connections at once | 4 | 12 |
| Requests waiting for one | 16, more fail with `busy` | |
| Time, including the wait | 30 seconds | |
| Request | 64 KB | |
| Answer | 1 MB | |
| Calls | 10 in two seconds, and the module is closed above 20, which includes its answers to Qne's regular question | |

The limits belong to the module, so opening it again does not reset them. Three modules together can still use all connections; a fourth then waits at most until their requests time out.

## Which servers are trusted

A certificate must pass both steps. Neither is meant to use the network: `rustls` never does, and Windows is told not to. A test shows this for the address of an issuer. For revocation lists, online checks and updates of Windows' own lists it rests on Windows' documentation.

1. **`rustls` checks the chain** up to an authority that is on Mozilla's list, which is part of Qne, or among those that Windows trusts for servers. An authority in Windows' store of untrusted certificates is left out, whichever list it is on, and also where another authority vouches for it.
2. **Windows can veto.** It judges the same certificates from what it has on the computer, and the connection fails if it finds one that is explicitly distrusted or known to be revoked, or if it cannot judge. That Windows does not know an authority is no veto, because Windows loads many of them only when they are first needed.

What follows from joining both lists:

- **More authorities are trusted than by Windows or Firefox alone.** One that either of them accepts is enough. A mistake of any of them affects every module.
- **Authorities added to Windows count.** Companies and virus scanners use this to read traffic, and can read that of modules as well. So can any program that gets the user to accept an authority.
- **An authority or a server's certificate in Windows' store of untrusted certificates is refused**, also if Mozilla lists the authority, the server does not send it, or another authority has signed for it. An authority counts by its name and key, so all its certificates are refused. An entry that `rustls` cannot read counts only for that very certificate; none was found on the computer where this was tried. The store is read for every connection. A test on CI shows this with the real store.
- **Other distrust in Windows is noticed only in part.** Windows can judge only certificates that it has or that the server sends, and it builds its own path, which may differ from the one that `rustls` used. Microsoft's own list of untrusted certificates should count, but that is not tested.
- **Removing an authority from Windows is not distrust.** If Mozilla lists it, it stays trusted. What Windows trusts is read once, before the first request.
- **Partial distrust is not recognised**, such as Microsoft's or Mozilla's rules that an authority counts only for certificates issued before some date.
- Mozilla's list is as old as the Qne version.

## Risks accepted with this decision

- **A module can send whatever it knows to its hosts at any time, without a click.** That is what the permission means, and a test shows it. Today a module knows what the user enters in it, the theme and the language.
- **Revocation is not checked.** Only revocations that Windows already has on the computer are noticed. Someone who has stolen the key of a listed host's certificate and can get into the connection can pose as that host until the certificate expires, even if it was revoked long ago. An online check would tell others which hosts are used, and would let certificates choose addresses that Qne calls.
- **The hosts learn the user's IP address**, as with any website. What they do with the data is outside Qne's control.
- **Public addresses in the user's own network**, as with IPv6, cannot be told apart. Such a device can be sent a TLS greeting but no request, unless it has a trusted certificate for the host.
- **The user sees the hosts before installing**, and new ones before an update. After that there is no place yet that shows them.
- Servers that leave out an intermediate certificate, and networks that allow only a proxy, do not work.
- Text only. Bytes that are not UTF-8 are replaced.

## Left for later

- **An interface to take the permission away and to see what a module did.** The contract is there, and works for the shell only:
  - `network_access(id)` returns the hosts, whether the module may use them, and its last 100 requests with host, method, time, duration, body sizes and outcome. Path, headers and content are left out, because they can hold secrets. Requests that Qne refuses before they start are not recorded. A module can push older entries out with many small requests, so this is no proof of what it did.
  - `allow_network(id, allowed)` takes the network away from a module, also while it is open, or gives it back.
  - Both last until Qne ends. **The choice must be stored before an interface offers it**, or the network would silently return after a restart. A choice per host can be added as a further argument.
- Revocation without the online check, for example with Mozilla's compressed lists.
- A limit on the amount of data per day, proxies, and binary content.

## Alternatives

- **Opening the frame's CSP for the listed hosts:** the browser would send cookies of its own, follow redirects, and reach private addresses, and the dead proxy of ADR-0007 would have to go.
- **Windows' own TLS**, also through `rustls-platform-verifier`: to check a certificate, Windows fetches the address that the certificate names for its issuer. A listed host could thereby make Windows send a GET request to any address, also on the user's network. A test shows this.
- **Only the list in Windows, without fetching:** sites would fail whose authority this computer has not needed before.
- **Only Mozilla's list:** modules would not work behind a company's or virus scanner's inspection.

## Reversal

Without the call, modules answer `unknown` again. Nothing is stored.
