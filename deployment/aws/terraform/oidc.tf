# ---------------------------------------------------------------------------
# oidc.tf — GitHub Actions OpenID Connect (AWS IAM OIDC identity provider).
#
# Lets GitHub Actions assume aws_iam_role.horserun_ci (see ecr.tf) with
# short-lived credentials instead of static AWS access keys.
#
# THUMBPRINT NOTE: AWS IAM validates the GitHub OIDC token against the
# INTERMEDIATE CA thumbprint, NOT the leaf cert. Fetching it dynamically via
# `data.tls_certificate` grabs the leaf cert, which is the WRONG value and
# causes "Not authorized to perform sts:AssumeRoleWithWebIdentity" at runtime.
# The correct GitHub Actions intermediate-CA thumbprint (from AWS docs) is
# pinned below. If GitHub rotates their CA in future, update this value.
#
# This provider is a singleton per AWS account; if one already exists in the
# account, terraform will plan a replacement — verify with `terraform plan`
# first (or import the existing provider).
# ---------------------------------------------------------------------------

resource "aws_iam_openid_connect_provider" "github" {
  url            = "https://token.actions.githubusercontent.com"
  client_id_list = ["sts.amazonaws.com"]
  thumbprint_list = ["6938fd4d98bab03faadb97b34396831e3780aea1"]
}
