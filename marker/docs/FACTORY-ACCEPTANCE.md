# Factory acceptance checklist

BETA Cutting Room is tested by automated tests and headless browser runs (see
the [release notes](RELEASE-1.0.0.md)). These tests do not replace checks on
your own computers, printers, plotters and cutters. Do the checks below before
you cut production fabric with BETA. Write down the date, the BETA version, the
machine and the person for each check.

## Computers and recovery

- [ ] Install, start, save, reopen, upgrade and uninstall on a clean Windows PC
  with a standard user account. Check file associations and long paths.
- [ ] Test Windows 10 and Windows 11 (x64), including a PC without WebView2.
- [ ] Work with the network switched off. BETA needs no internet.
- [ ] Close BETA by force (or switch off the power) during work, then reopen.
  Check that the work comes back, also for a large project.
- [ ] Save a project file, open it on another computer and compare the orders,
  markers, lays and rolls.

## Printers, plotters and cutters

- [ ] Print the 100 mm scale square and a tiled full-size pattern on your real
  printer. Measure them with a steel rule.
- [ ] Plot a known-size PLT on your real plotter. Check the feed direction, the
  axes, rotation, units, labels, the title block and clipped edges. Calibrate
  the plotter profile (Plot and print, Calibrate the plotter) if a size is off.
- [ ] Prove a safe sample on your real cutter with an approved profile. Check
  blade offsets, origin, units, cutting order and the emergency stop. Generic
  ISO output is not machine acceptance.
- [ ] Print bundle tickets and piece stickers on your label printer and scan a
  QR code with your scanner.

## The day's work

- [ ] With a trained operator, go once through the whole day: style, pattern,
  marker, order, cut plan, approve the markers, rolls, spreading, cutting,
  bundles, re-cut and issue to sewing.
- [ ] Compare the cloth that BETA plans with the cloth you really use for a few
  lays (end allowance, splices, returned ends).
- [ ] Review the English words with your operators: garment terms, messages,
  small screens and printed documents.
- [ ] Check keyboard use, focus, screen-reader labels and contrast for the
  people who will use it.

## Server and network (only if you run `beta-marker serve`)

- [ ] Keep the server on your own network. Read [SELF-HOSTING](SELF-HOSTING.md)
  and [SECURITY](../SECURITY.md): tokens, roles, loopback defaults, allowed
  hosts and origins, body limits.
- [ ] Check HTTPS, firewall rules, backup and restore, and log retention on the
  target network.
- [ ] Give each person their own token and role; replace a token when a person
  leaves.

BETA has had no independent security audit and no outside expert review of the
code yet. Treat this list as the minimum before production use.
