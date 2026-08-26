# ---------------------------------------------------------------------------
# oidc.tf — GitHub Actions OpenID Connect (AWS IAM OIDC identity provider).
#
# Lets GitHub Actions assume aws_iam_role.horserun_ci (see ecr.tf) with
# short-lived credentials instead of static AWS access keys.
#
# THUMBPRINT NOTE: AWS IAM validates the GitHub OIDC token against the
# INTERMEDIATE CA thumbprint (the cert that signs the token), NOT the leaf cert
# or the root. GitHub currently signs with the Let's Encrypt "YR2" intermediate
# (SHA-1 2d74d6df...). Fetching it dynamically via `data.tls_certificate` grabs
# the leaf cert (227203b5...), and the older documented value 6938fd4d... is no
# longer the active signer — both cause "Not authorized to perform
# sts:AssumeRoleWithWebIdentity" at runtime. The YR2 intermediate thumbprint is
# pinned below; if GitHub rotates CAs again, re-derive it from the served chain
# (the second cert in `openssl s_client -showcerts`).
#
# This provider is a singleton per AWS account; if one already exists in the
# account, terraform will plan a replacement — verify with `terraform plan`
# first (or import the existing provider).
# ---------------------------------------------------------------------------

resource "aws_iam_openid_connect_provider" "github" {
  url            = "https://token.actions.githubusercontent.com"
  client_id_list = ["sts.amazonaws.com"]
  thumbprint_list = ["2d74d6dfd96eea55ad7baafa0d3c6552b2dadc37"]
}
