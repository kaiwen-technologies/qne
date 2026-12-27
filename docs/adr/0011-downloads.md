# ADR-0011: Downloading the module list and packages

Status: Accepted by the owner on 2026-12-28.

## Context

Qne takes signed packages and catalogs from a local folder. The specification (sections 22, 23 and 41-43) wants them from the internet without a server of our own: a static file host such as GitHub Pages for the catalog, and GitHub Releases for the packages. ADR-0003 and ADR-0006 already decide what is trusted, so a download only has to bring bytes, and to cost the user no more than necessary.

## Decision

1. **Nothing that is downloaded is trusted.** The package manager checks signatures, digests, sizes and versions, exactly as for files from a folder. A package is installed only after all of it is on the disk and fits the signed catalog. Until then the installed version stays as it is and can be used.
2. **Qne connects to nothing by itself.** The list is loaded when the user presses "Check for updates", a package when the user installs or updates it. The size is shown before. Regular checks belong to WP-05, together with a setting and metered connections.
3. **Layout on the server.** One folder with `catalog.dsse.json`, and `<version>.root.dsse.json` for every root after the first. Its address is built into the app; the catalog holds the address of each package. New roots are fetched before the catalog, at most eight in one check.
4. **HTTPS only**, with the certificate rules of ADR-0009, to public addresses only and never to an address written out as numbers, without cookies, proxy or `Referer`. The request says that it comes from Qne, but not from whom or from which version.
5. **Redirects are followed**, at most five and only to HTTPS. GitHub leads from a release to a storage host whose name it may change. This is looser than for modules, whose hosts the user has agreed to. Here the user agrees to a package, and the signed digest decides whether it is the right one.
6. **Limits:** 8 MiB for a catalog and 64 KiB for a root; a package only up to its signed size, and never more than the 256 MiB that the package manager accepts. More than that is not read. A connection ends after 30 seconds without a byte; the list after 5 minutes and a package after an hour in any case.
7. **Nothing is loaded twice without need.** An unchanged list is answered with 304 (`ETag`). A package that was interrupted, stopped or cut off by a restart goes on where it stopped, if the server can do that. A finished one that could not be installed, for example because the module was open, is kept. A part is removed when it is wrong, after the installation, when the catalog no longer names it, or when another version of the module is loaded.
8. **One package at a time**, with its progress and a Stop button. Other modules and the installed version of the same one can be used meanwhile. If the window is loaded again, the download is shown again.
9. **No automatic retries.** The user sees that it failed and what is kept, and decides. On a paid connection a retry costs money.
10. The page shows the date of the list, and says when it is too old to install from.

## Consequences

- The file host sees the user's IP address, when they check and which package they load. So does everyone the host leads to.
- Whoever controls the host or the connection can withhold a new list until the old one expires, but not replace it. The date on the page is the only sign.
- There is no address yet, because the owner's root key does not exist. Release builds therefore load nothing, and all tests use a server on the same computer. **GitHub itself has not been tested.**
- A part file can be changed by programs of the same Windows account. The digest is checked again on a private copy before anything is installed.
- A damaged part from an earlier attempt is noticed only when the package is complete. It is then removed, and the next attempt loads all of it.
- Free disk space is not checked beforehand. A full disk ends the download with a general message.
- A server that asks to wait (`Retry-After`) is not obeyed automatically, because nothing is retried automatically. The message does not say how long to wait.

## Alternatives

- **The hosts of ADR-0009's rule for modules, without redirects:** GitHub Releases could not be used.
- **A fixed list of redirect targets:** breaks when GitHub renames its storage, and adds nothing to the digest.
- **Loading into memory:** simple, but nothing would survive a cut connection, which matters most on mobile connections.
- **The operating system's transfer service (BITS):** goes on without Qne, but with Windows' own TLS, which ADR-0009 rejected, and beyond the user's sight.

## Reversal

Remove the source `Web`. Packages then come from a folder again; installed modules are not affected.
