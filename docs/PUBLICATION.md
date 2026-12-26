# Opening the repository

Changing repository visibility and publishing a release are separate decisions. Keep both manual. Use [GitHub's visibility guide](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/setting-repository-visibility) to review what becomes visible, including earlier Actions logs.

## While private

1. Confirm the repository owner, visibility and default branch. Keep wiki and projects off unless someone maintains them. Enable issues, dependency alerts and security updates.
2. In **Settings → Actions → General**, allow only the GitHub-owned actions used here, require complete commit SHAs, set default workflow permissions to read and turn off approval of pull requests by Actions. Keep sharing with other repositories disabled. The release workflow grants write access only to the job that creates a draft.
3. Review every branch and tag, commit and tagger identity, issue, discussion, pull request, workflow log, artifact, release, environment and repository variable that may become visible. Remove sensitive material at its source before opening. If a credential was ever exposed, revoke it first. [GitHub's sensitive data guide](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository) describes the limits of rewriting Git history.
4. In a separate full clone run the [contributor checks](../CONTRIBUTING.md). Use `git fetch --tags` and `npm run audit:public`. The scanner checks known patterns in locally available refs, history, index and non-ignored working files. It cannot inspect GitHub settings, external copies or the meaning of arbitrary text and pixels. Review all intended public files and open each image.
5. Check both READMEs, license, third-party notices, security reporting and a [manual release preview](RELEASING.md) from the reviewed commit. Do not tag it just to test packaging.

### Local address review

Only the maintainer's pre-publication check (`npm run audit:public`) searches for email addresses in author and committer fields, messages, tags, names and file contents. Review flagged object IDs locally and distinguish intended public contact details from accidental disclosures. Never paste the findings or the addresses into CI logs. A local finding is a reminder to review the context. Contributors choose their own Git identity. CI and release workflows use `npm run audit:ci` and do not enforce an email policy.

## Repository protections

Use [branch protection](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches) when the plan supports it. For `main`, prevent force pushes and deletion. Require the **Verify** check from GitHub Actions before merging and resolve all review conversations. Keep the approval count at zero while only one maintainer is available. Review exceptions before enforcing rules for administrators. Prevent updates and deletion of existing `v*` tags.

## At the approved visibility change

Some options become available only on a public repository. Check them before accepting external contributions.

- Under **Actions**, [require approval for workflow runs from all outside collaborators](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/approve-runs-from-forks). Review workflow and script changes before approving a run. Keep pull request jobs read-only.
- Enable [private vulnerability reports](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing-information-about-vulnerabilities/privately-reporting-a-security-vulnerability), verify the link in [SECURITY.md](../SECURITY.md) and review the public contact information.
- Check secret scanning and [repository push protection](https://docs.github.com/en/code-security/secret-scanning/introduction/about-push-protection). Review findings instead of bypassing them. Confirm dependency alerts and branch protections are still enabled.
- Inspect the repository while signed out. Check both README screenshots, Actions logs and visible files. Keep release publication separate.
