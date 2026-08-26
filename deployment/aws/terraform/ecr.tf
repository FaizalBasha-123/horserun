# ---------------------------------------------------------------------------
# ecr.tf — ECR image repositories + IAM roles for the CI/CD flow.
#
# This backs the "CI builds -> push to ECR -> VM pulls + retags -> deploy ->
# stop" automation in .github/workflows/build-deploy.yml.
#
# Two roles are provisioned here:
#   1. ci_runner  — assumed by GitHub Actions via AWS OIDC. Can push to ECR,
#      start/stop the EC2 instance, and send SSM commands to it.
#   2. instance   — attached to the EC2 instance. Lets the VM pull from ECR
#      (no static AWS keys on the box) and lets SSM run commands on it.
# ---------------------------------------------------------------------------

locals {
  ecr_repos = {
    platform  = "horserun_platform"
    dashboard = "horserun_dashboard"
    postgres  = "horserun_postgres"
    na        = "horserun_na"
  }
}

# ---- ECR repositories ------------------------------------------------------
resource "aws_ecr_repository" "horserun" {
  for_each             = local.ecr_repos
  name                 = each.value
  image_tag_mutability = "MUTABLE"
  force_delete         = true

  image_scanning_configuration {
    scan_on_push = true
  }

  tags = merge(var.tags, { Name = "horserun-ecr-${each.key}" })
}

# Lifecycle: keep last 10 images per repo so old builds don't accumulate.
resource "aws_ecr_lifecycle_policy" "horserun" {
  for_each = aws_ecr_repository.horserun
  repository = each.value.name

  policy = jsonencode({
    rules = [{
      rulePriority = 1
      description  = "Keep last 10 images"
      selection = {
        tagStatus   = "any"
        countType   = "imageCountMoreThan"
        countNumber = 10
      }
      action = { type = "expire" }
    }]
  })
}

# ---- Instance role: SSM core + ECR pull (used by the VM) -------------------
resource "aws_iam_role" "horserun_instance" {
  name = "horserun-instance-role"

  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Principal = { Service = "ec2.amazonaws.com" }
      Action    = "sts:AssumeRole"
    }]
  })

  tags = var.tags
}

# SSM managed policy lets the VM run commands via aws ssm send-command and
# register the SSM agent (no inbound SSH needed for CI->VM commands).
resource "aws_iam_role_policy_attachment" "horserun_instance_ssm" {
  role       = aws_iam_role.horserun_instance.name
  policy_arn = "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore"
}

# ECR pull permission for the VM.
resource "aws_iam_role_policy" "horserun_instance_ecr" {
  name = "horserun-instance-ecr-pull"
  role = aws_iam_role.horserun_instance.id

  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect = "Allow"
      Action = [
        "ecr:GetAuthorizationToken",
        "ecr:BatchGetImage",
        "ecr:GetDownloadUrlForLayer",
      ]
      Resource = "*"
    }]
  })
}

# CI repo-sync bucket: the VM downloads the repo tarball the CI runner uploads
# (SSM has a per-parameter size limit, so a full repo tarball goes via S3).
resource "aws_iam_role_policy" "horserun_instance_s3" {
  name = "horserun-instance-s3-read"
  role = aws_iam_role.horserun_instance.id

  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect = "Allow"
      Action = ["s3:GetObject"]
      Resource = "${aws_s3_bucket.ci_sync.arn}/*"
    }]
  })
}

resource "aws_iam_instance_profile" "horserun_instance" {
  name = "horserun-instance-profile"
  role = aws_iam_role.horserun_instance.name
}

# Bucket used to stage the repo tarball between the CI runner and the VM.
# A single global name would collide across accounts, so it's suffixed with
# the account id.
resource "aws_s3_bucket" "ci_sync" {
  bucket = "horserun-ci-sync-${data.aws_caller_identity.current.account_id}"
  tags   = merge(var.tags, { Name = "horserun-ci-sync" })
}

resource "aws_s3_bucket_server_side_encryption_configuration" "ci_sync" {
  bucket = aws_s3_bucket.ci_sync.id
  rule {
    apply_server_side_encryption_by_default {
      sse_algorithm = "AES256"
    }
  }
}

resource "aws_s3_bucket_public_access_block" "ci_sync" {
  bucket                  = aws_s3_bucket.ci_sync.id
  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

data "aws_caller_identity" "current" {}

# ---- CI runner role: assumed by GitHub Actions via OIDC --------------------# The OIDC provider must exist first (see oidc.tf). The role trusts only this
# repo's branches. The <account>/<repo> subject maps to the GitHub repo that
# owns the workflow (see AGENTS.md: never use long-lived AWS keys).
resource "aws_iam_role" "horserun_ci" {
  name = "horserun-ci-runner"

  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Principal = { Federated = aws_iam_openid_connect_provider.github.arn }
      Action    = "sts:AssumeRoleWithWebIdentity"
      Condition = {
        StringEquals = {
          "token.actions.githubusercontent.com:aud" = "sts.amazonaws.com"
        }
        StringLike = {
          # GitHub's OIDC sub format (verified from a live token 2026-08-26):
          #   repo:<owner>@<owner_id>/<repo>@<repo_id>:ref:refs/heads/main
          "token.actions.githubusercontent.com:sub" = "repo:${var.github_owner}@*/${var.github_repo}@*:*"
        }
      }
    }]
  })

  tags = var.tags
}

# CI needs: ECR push, ECR auth (for both push and later pull-as-CI is unused),
# EC2 start/stop/describe, SSM send-command, and read of the terraform state
# outputs via ec2 describe (instance id can be passed as a secret/var instead).
resource "aws_iam_role_policy" "horserun_ci" {
  name = "horserun-ci-runner-policy"
  role = aws_iam_role.horserun_ci.id

  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [
      {
        Sid    = "ECRPush"
        Effect = "Allow"
        Action = [
          "ecr:GetAuthorizationToken",
          "ecr:BatchCheckLayerAvailability",
          "ecr:PutImage",
          "ecr:InitiateLayerUpload",
          "ecr:UploadLayerPart",
          "ecr:CompleteLayerUpload",
        ]
        Resource = "*"
      },
      {
        Sid    = "EC2Lifecycle"
        Effect = "Allow"
        Action = [
          "ec2:StartInstances",
          "ec2:StopInstances",
          "ec2:DescribeInstances",
          "ec2:DescribeInstanceStatus",
        ]
        Resource = "*"
      },
      {
        Sid    = "SSMRunCommand"
        Effect = "Allow"
        Action = [
          "ssm:SendCommand",
          "ssm:DescribeInstanceInformation",
          "ssm:GetCommandInvocation",
        ]
        Resource = "*"
      },
      {
        Sid    = "S3Sync"
        Effect = "Allow"
        Action = ["s3:PutObject", "s3:GetObject", "s3:DeleteObject"]
        Resource = "${aws_s3_bucket.ci_sync.arn}/*"
      },
    ]
  })
}
