# System printing: manual checklist (P8.5)

The automated tests use `mcad_platform::VirtualPrinter`. These checks need a real print
system on each edition, so they are run by hand. Each run is recorded in `docs/STATUS.md`.

Status: **not run.** No edition implements `Printer` yet, so each check below is blocked.

## macOS
- [ ] The printer list shows the printers the system offers.
- [ ] A one-page drawing prints at fit scale on A4 and on A3, with the margins of the page setup.
- [ ] Two copies print as two copies, and the job name is the drawing name.
- [ ] Cancelling the system print dialog sends no job.

## Windows
- [ ] The printer list matches the Windows printers and the default printer is marked.
- [ ] A one-page drawing prints at fit scale on A4 and on A3, with the margins of the page setup.
- [ ] Two copies print as two copies.
- [ ] Cancelling the Windows print dialog sends no job.

## Web
- [ ] Print opens the browser's print dialog with the PDF or page.
- [ ] Cancelling the browser dialog sends no job.

## Virtual printer (automated)
- [x] Lists the names it was given.
- [x] Keeps every valid job, in order.
- [x] Refuses zero copies, a non-PDF job, and an unknown printer name.
