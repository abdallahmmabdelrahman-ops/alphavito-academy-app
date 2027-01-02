# Microsoft Store copy of the Windows app

The Windows app is shipped two ways from the same code:

- **The .exe installer** from the academy website (`release.yml`). It is signed with the Alphavito
  certificate, which Windows does not know, so Smart App Control blocks it and SmartScreen warns.
  It updates itself from the downloads repository.
- **The Microsoft Store package** (`store.yml`, this folder). Microsoft signs it when it is
  published, so Windows installs it without those warnings. A Store copy updates through the Store:
  on every start it asks the Store for a newer version and installs it before the academy opens
  (see `src-tauri/src/store.rs`), so updates are still forced.

The exam lock, the security key and the one-computer lock work the same in both copies.

## Publishing in the Store (done by the account owner)

1. **Partner Center account.** Sign up at https://storedeveloper.microsoft.com as a company
   (Alphavito). Registration is free. Microsoft checks the company before the first app can be
   published.
2. **Reserve the name** "Alphavito Academy" (Apps and games > New product > MSIX or PWA app).
3. **Copy the identity** from Product management > Product identity: Package/Identity/Name,
   Package/Identity/Publisher and Package/Properties/PublisherDisplayName.
4. **Build the package.** Actions > "Build the Microsoft Store package" > Run workflow, with the
   version and those three values. Download the artifact and keep `AlphavitoAcademy_<version>_x64.msix`.
5. **Submission** in Partner Center:
   - Pricing and availability: free. To let only students find it, choose "Make this product
     available but not discoverable in the Store" and share the direct link.
   - Properties: category Education; privacy policy URL (required for desktop apps).
   - Age ratings questionnaire.
   - Packages: upload the `.msix` (not the `_test` one).
   - Store listing: description and at least one screenshot.
   - Submission options > restricted capabilities, `runFullTrust`: "Desktop exam app. During an exam
     it blocks the keyboard except the arrow keys, closes screen-capture programs after the person
     agrees, and keeps the security key in the TPM chip."
   - Notes for certification: a test academy account the reviewers can sign in with, and that the
     exam lock only starts on an exam page and ends when it closes.
6. Each later version: run the workflow with a higher version and upload the new `.msix` in a new
   submission.

## Trying the test package before the Store (isolated lab only)

`AlphavitoAcademy_<version>_x64_test.msix` from pull-request CI is signed with a throwaway certificate, so Windows only
installs it after that certificate is trusted on the computer: double-click
`AlphavitoAcademy_store_test.cer` > Install Certificate > Local Machine > "Trusted People", then
double-click the `_test.msix`. Remove the certificate again afterwards (certlm.msc > Trusted People).
Only pull-request CI builds use the isolated test identity and the `store-test` feature. Manual production builds do not include that feature or a self-signed test package. Never distribute the test certificate or sideloaded test build to students or disable Smart App Control. Use a Partner Center package flight to validate a genuine Store-signed install and the actual Store update flow on Windows 11 25H2 with Smart App Control enabled. Confirm fresh install, update consent/rejection, offline error, restart, and exam lock exit on a disposable reviewer account before wide rollout. Do not publish real student credentials. Keep the existing installer distribution unchanged until the Store flight passes.
