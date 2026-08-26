output "instance_id" {
  description = "EC2 instance ID"
  value       = aws_instance.horserun.id
}

output "public_ip" {
  description = "Public IP of the Horserun instance"
  value       = aws_instance.horserun.public_ip
}

output "public_dns" {
  description = "Public DNS name of the Horserun instance"
  value       = aws_instance.horserun.public_dns
}

output "data_volume_id" {
  description = "EBS data volume ID (mount at /opt/horserun)"
  value       = aws_ebs_volume.horserun_data.id
}

output "ssh_command" {
  description = "Example SSH command to reach the instance"
  value       = "ssh -i <your-key.pem> ubuntu@${aws_instance.horserun.public_ip}"
}

output "ecr_repository_urls" {
  description = "ECR repository URLs for the four horserun images (for CI push)"
  value = {
    platform  = aws_ecr_repository.horserun["platform"].repository_url
    dashboard = aws_ecr_repository.horserun["dashboard"].repository_url
    postgres  = aws_ecr_repository.horserun["postgres"].repository_url
    na        = aws_ecr_repository.horserun["na"].repository_url
  }
}

output "ci_runner_role_arn" {
  description = "ARN of the IAM role GitHub Actions assumes via OIDC"
  value       = aws_iam_role.horserun_ci.arn
}
