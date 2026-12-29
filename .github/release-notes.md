## Rifare le esportazioni fatte con v0.1.0-rc.7 o precedenti

Una versione precedente (al più tardi la rc.7) è stata provata con dati reali
di un archivio. Da allora il calcolo di dosi, conteggi e nomi degli esami è
cambiato: controllare qualche esame sulla console.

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

- **Un nome per tipo di esame**: `CHEST LAT`, `THORAX LATERAL` e `TORACE LL`
  sono tutti `RX TORACE LL`. I nomi di file e cartelle non sono mai usati.
- **Una volta per esposizione**: copie dello stesso file, e schermate accanto
  alle radiografie o a un report che elenca gli scatti, non raddoppiano le
  dosi; i valori che ha solo il report di dose sono aggiunti; le somme non sono
  elencate.
- **Segnalati**: un apparecchio i cui valori differiscono dai suoi report di
  dose di un fattore come 10, e un report archiviato sotto un altro studio.
- **Nel file** le dosi sono numeri (si possono sommare) e le date sono date (si
  può ordinare). Il foglio *Note* nomina gli esami da controllare e conta ciò
  che è rimasto fuori.
- **Modalità**: `RG` e `DF` sono esami, `OP` non più. I file saltati sono
  contati per modalità.
- **Riga di comando**: un anno di `--year` che l'archivio non ha è nominato; se
  non ce n'è nessuno, non viene scritto niente. Codici di uscita: 0 scritto,
  1 non scritto, 2 argomenti errati, 3 scritto con un altro nome. `--output` non
  sovrascrive file DICOM.
- **Finestra**: chiusa durante un'esportazione, si chiude quando il file è
  salvato.
- I valori enormi che al programma non servono non vengono più caricati in
  memoria.

## Redo exports made with v0.1.0-rc.7 or earlier

An earlier version (rc.7 at the latest) was tested with real data from one
archive. Doses, counts and exam names have been worked out differently since:
check a few exams on the console.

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

- **One name per exam kind**: `CHEST LAT`, `THORAX LATERAL` and `TORACE LL` are
  all `RX TORACE LL` (`XR CHEST LAT` in English). File and folder names are
  never used.
- **Once per exposure**: copies of a file, and screenshots beside radiographs
  or beside a report that lists the shots, no longer double a dose; values that
  only the dose report has are added; sums are not listed.
- **Named for checking**: a device whose values differ from its dose reports by
  a factor such as 10, and a report filed under another study.
- **In the workbook** doses are numbers (they can be added up) and dates are
  dates (they sort). The *Notes* sheet names the exams to check and counts what
  was left out.
- **Modalities**: `RG` and `DF` are exams, `OP` no longer is. Skipped files are
  counted by modality.
- **Command line**: a `--year` that the archive does not have is named; if none
  is there, nothing is written. Exit codes: 0 written, 1 not written, 2 wrong
  arguments, 3 written under another name. `--output` does not overwrite DICOM
  files.
- **Window**: closed during an export, it closes once the file is saved.
- Huge values that the program does not need are no longer read into memory.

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
