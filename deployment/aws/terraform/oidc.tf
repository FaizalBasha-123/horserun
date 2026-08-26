# ---------------------------------------------------------------------------
# oidc.tf — GitHub Actions OpenID Connect (AWS IAM OIDC identity provider).
#
# Lets GitHub Actions assume aws_iam_role.horserun_ci (see ecr.tf) with
# short-lived credentials instead of static AWS access keys.
#
# This provider is a singleton per AWS account; if one already exists in the
# account, terraform will plan a replacement — verify with `terraform plan`
# first (or import the existing provider).
# ---------------------------------------------------------------------------

data "tls_certificate" "github" {
  url = "https://token.actions.githubusercontent.com/.well-known/openid-configuration"
}

resource "aws_iam_openid_connect_provider" "github" {
  url            = "https://token.actions.githubusercontent.com"
  client_id_list = ["sts.amazonaws.com"]
  thumbprint_list = [data.tls_certificate.github.certificates[0].sha1_fingerprint]
}
