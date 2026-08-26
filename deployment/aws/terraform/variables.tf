variable "region" {
  description = "AWS region to deploy into"
  type        = string
  default     = "us-east-1"
}

variable "instance_type" {
  description = "EC2 instance type (GPU instance, e.g. g4dn.2xlarge / g5.2xlarge)"
  type        = string
  default     = "g4dn.2xlarge"
}

variable "ami_id" {
  description = "AMI ID (Ubuntu 22.04 GPU). Leave empty to use the default Ubuntu 22.04 x86_64 AMI"
  type        = string
  default     = ""
}

variable "key_name" {
  description = "Name of an existing EC2 key pair for SSH access"
  type        = string
}

variable "subnet_id" {
  description = "VPC subnet ID to launch the instance in"
  type        = string
}

variable "data_volume_size_gb" {
  description = "Size (GB) of the additional EBS data volume mounted at /opt/horserun"
  type        = number
  default     = 200
}

variable "data_volume_type" {
  description = "EBS volume type for the data volume"
  type        = string
  default     = "gp3"
}

variable "ssh_cidr_blocks" {
  description = "CIDR blocks allowed to reach SSH (port 22)"
  type        = list(string)
  default     = ["0.0.0.0/0"]
}

variable "tags" {
  description = "Tags applied to all resources"
  type        = map(string)
  default = {
    Project = "horserun"
    Managed = "terraform"
  }
}

variable "github_owner" {
  description = "GitHub org/user that owns the CI repository (for OIDC trust)"
  type        = string
  default     = "FaizalBasha-123"
}

variable "github_repo" {
  description = "GitHub repository name (for OIDC trust)"
  type        = string
  default     = "horserun"
}
