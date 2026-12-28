## Dose DAP: leggere prima di usare i dati

- Il tag DICOM `(0018,115E)` è in **dGy·cm²** per lo standard, ma alcuni
  apparecchi scrivono già in **Gy·m²**: scambiare le due unità sbaglia di
  100 000 volte. Ora **l'unità la sceglie il programma**, esame per esame: dal
  report di dose dell'esame; se manca, da quelli dello stesso apparecchio;
  altrimenti lo standard. Solo per un apparecchio senza alcun report, con
  numeri tutti impossibili in dGy·cm², assume Gy·m², e lo scrive.
- Il foglio *Note* dice quale unità è stata usata e su che base. Si può forzare
  l'unità (scheda «Anni e filtri», oppure `--dap-unit dgycm2|gym2`); la scelta
  non viene ricordata. I valori implausibili sono evidenziati in giallo.
- La dose di ingresso (Entrance Dose) non è più riportata nella colonna DAP.
- Per ogni studio sono riportati tutti i valori DAP, uno per colonna, non la
  somma.
- **Rifare le esportazioni fatte con v0.1.0-rc.1**: i valori possono differire.
  Se l'apparecchio segue lo standard, le dosi grezze sotto 0,1 dGy·cm²
  risultavano 100 000 volte troppo alte.
- Controllare sempre i valori sulla console dell'apparecchio.

## DAP dose: read this before using the data

- DICOM tag `(0018,115E)` is in **dGy·cm²** by the standard, but some devices
  already write **Gy·m²**: reading one as the other is wrong by a factor of
  100,000. **The program now chooses the unit**, exam by exam: from the exam's
  dose report; without one, from those of the same device; otherwise the
  standard. Only for a device with no report at all, whose numbers are all
  impossible in dGy·cm², does it assume Gy·m², and it says so.
- The *Notes* sheet says which unit was used and why. A unit can be forced
  (Years & Filters card, or `--dap-unit dgycm2|gym2`); the choice is not
  remembered. Implausible values are highlighted in yellow.
- An entrance dose is no longer put in the DAP column.
- Each study shows all its DAP values, one per column, not their sum.
- **Redo exports made with v0.1.0-rc.1**: values can differ. If your device
  follows the standard, raw doses under 0.1 dGy·cm² came out 100,000 times too
  high.
- Check the values against the device console.

## Novità di questa versione

- **Scelta dei tipi di esame**: in «Anni e filtri» si spuntano quelli da
  esportare, con una casella di ricerca (da riga di comando `--exam`). La scelta
  non viene ricordata, e il file filtrato lo dice.
- **Numero di immagini** nel *Riepilogo Mensile* (e Giornaliero): sotto la
  tabella degli esami, la stessa tabella conta le immagini eseguite, comprese
  quelle che risultano solo dal report di dose.
- Provato con file di prova: controllare qualche esame sulla console.

## New in this version

- **Choose the exam types**: tick the ones to export under Years & Filters, with
  a search box (`--exam` on the command line). The choice is not remembered, and
  a filtered workbook says so.
- **Number of images** in the *Monthly* (and Daily) *Summary*: under the exam
  table, the same table counts the images taken, including shots that only the
  dose report lists.
- Tested with generated files: check a few exams on the console.

## Download

| File | Platform |
|---|---|
| `dicom_to_excel-@TAG@-x86_64-pc-windows-msvc.exe` | Windows 10/11, 64-bit |
| `dicom_to_excel-@TAG@-x86_64.AppImage` | Linux x86_64, glibc 2.28 or newer |
| `dicom_to_excel-@TAG@-aarch64-apple-darwin.zip` | macOS 11 or newer, Apple silicon |
| `dicom_to_excel-@TAG@-x86_64-apple-darwin.zip` | macOS 11 or newer, Intel (a Rust Tier 2 target) |

**None of the downloads is code-signed or notarized.** Check the SHA-256 sum
below before the first run.

- **Windows:** SmartScreen may block it: *More info → Run anyway*.
- **macOS:** unzip, open once (macOS refuses), then *System Settings → Privacy
  & Security → Open Anyway*.
- **Linux:** `chmod +x`, then run. Without FUSE add `--appimage-extract-and-run`.

## AVVERTENZA

**Non approvato medicalmente.** Non è un programma medico certificato e non
deve essere utilizzato per diagnosi, trattamenti o decisioni mediche. Fornito
"così com'è", senza garanzie; Bigm non si assume alcuna responsabilità. Chi
ripubblica o sviluppa a partire da questo programma deve attribuire il giusto
credito a Bigm. Testo completo nel README.

*Disclaimer: not medically approved; do not use it for diagnosis, treatment or
any medical decision. Provided "as is", without warranty. Credit to Bigm is
required when republishing. Full text in the README.*
