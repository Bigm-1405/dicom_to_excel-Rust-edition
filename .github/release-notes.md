## Rifare le esportazioni fatte con v0.1.0-rc.8 o precedenti

Una versione precedente (al più tardi la rc.7) è stata provata con dati reali
di un archivio. Da allora il calcolo di dosi, conteggi, nomi e righe degli
esami è cambiato: controllare qualche esame sulla console.

## Dose DAP: leggere prima di usare i dati

- Il tag DICOM `(0018,115E)` è in **dGy·cm²** per lo standard, ma alcuni
  apparecchi scrivono già in **Gy·m²**: scambiare le due unità sbaglia di
  100 000 volte. **L'unità la sceglie il programma**, immagine per immagine: dal
  report di dose dell'esame; se manca, da quelli dello stesso apparecchio, se
  concordano; per un apparecchio senza report utili, dalla grandezza dei numeri
  (almeno tre possibili solo in Gy·m² e nessuno solo in dGy·cm²); altrimenti lo
  standard.
- Il foglio *Note* dice quale unità è stata usata e su che base. Si può forzare
  l'unità (scheda «Anni e filtri», oppure `--dap-unit dgycm2|gym2`); la scelta
  non viene ricordata. I valori implausibili sono evidenziati in giallo.
- Per ogni esame sono riportati tutti i valori DAP, uno per colonna, non la
  somma. La dose di ingresso non è mai in queste colonne.

## Novità di questa versione

- **Una riga per ogni proiezione**: un torace in due proiezioni dà una riga
  `RX TORACE PA` e una `RX TORACE LL`, ciascuna con i propri valori; lo stesso
  vale per lati e parti del corpo diversi. Nei riepiloghi conta ogni riga.
- **La proiezione** è quella che dicono i file (descrizioni, report di dose,
  `ViewPosition`). Se non la dicono, il nome resta senza.
- **Una sola riga** quando non si può dire quale valore sia di quale.
- I messaggi dicono «esami» dove contano righe e «studi» dove contano visite.

## Redo exports made with v0.1.0-rc.8 or earlier

An earlier version (rc.7 at the latest) was tested with real data from one
archive. Doses, counts, exam names and rows have been worked out differently
since: check a few exams on the console.

## DAP dose: read this before using the data

- DICOM tag `(0018,115E)` is in **dGy·cm²** by the standard, but some devices
  already write **Gy·m²**: reading one as the other is wrong by a factor of
  100,000. **The program chooses the unit**, picture by picture: from the exam's
  dose report; without one, from those of the same device, if they agree; for a
  device with no report to go by, from the size of the numbers (at least three
  possible only in Gy·m² and none only in dGy·cm²); otherwise the standard.
- The *Notes* sheet says which unit was used and why. A unit can be forced
  (Years & Filters card, or `--dap-unit dgycm2|gym2`); the choice is not
  remembered. Implausible values are highlighted in yellow.
- Each exam shows all its DAP values, one per column, not their sum. The
  entrance dose is never in these columns.

## New in this version

- **One row for each projection**: a chest in two projections is a row
  `RX TORACE PA` and a row `RX TORACE LL` (`XR CHEST PA` and `XR CHEST LAT` in
  English), each with its own values; different sides and body parts likewise.
  Each row counts in the summaries.
- **The projection** is what the files say (descriptions, dose report,
  `ViewPosition`). Where they say none, the name has none.
- **One row** where it cannot be told which value is whose.
- Messages say "exams" where they count rows and "studies" where they count
  visits.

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
