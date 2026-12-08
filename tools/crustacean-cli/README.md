# crustacean

Run CrustaceanCAD without a window. It uses the same command layer as the editor.

```
crustacean run --open plan.dwg -c "CIRCLE" -c "5,5" -c "3" --save plan2.dxf --save plan2.pdf
crustacean run --script build.scr --save out.dwg
crustacean convert in.dxf out.dwg
crustacean info plan.dwg --list --type LINE
```

A script has one command or answer per line. `;` starts a comment and `<enter>` presses Enter.
If a command fails or is left waiting for input the exit status is 1 and nothing is saved
(use `--keep-going` to save anyway). Output formats follow the extension: `.dxf`, `.dwg`, `.pdf`.
