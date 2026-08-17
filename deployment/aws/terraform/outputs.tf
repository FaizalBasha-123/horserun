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
