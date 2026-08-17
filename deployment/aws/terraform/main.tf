data "aws_ami" "ubuntu" {
  count = var.ami_id == "" ? 1 : 0

  most_recent = true
  owners      = ["099720109477"] # Canonical

  filter {
    name   = "name"
    values = ["ubuntu/images/hvm-ssd/ubuntu-jammy-22.04-amd64-server-*"]
  }

  filter {
    name   = "virtualization-type"
    values = ["hvm"]
  }
}

locals {
  ami = var.ami_id != "" ? var.ami_id : data.aws_ami.ubuntu[0].id
}

resource "aws_security_group" "horserun" {
  name        = "horserun-sg"
  description = "Horserun platform ingress (SSH + gateway + dashboard + keycloak)"
  tags        = var.tags

  ingress {
    description = "SSH"
    from_port   = 22
    to_port     = 22
    protocol    = "tcp"
    cidr_blocks = var.ssh_cidr_blocks
  }

  ingress {
    description = "Horserun API gateway"
    from_port   = 4000
    to_port     = 4000
    protocol    = "tcp"
    cidr_blocks = ["0.0.0.0/0"]
  }

  ingress {
    description = "Horserun dashboard"
    from_port   = 1250
    to_port     = 1250
    protocol    = "tcp"
    cidr_blocks = ["0.0.0.0/0"]
  }

  ingress {
    description = "Keycloak"
    from_port   = 1260
    to_port     = 1260
    protocol    = "tcp"
    cidr_blocks = ["0.0.0.0/0"]
  }

  egress {
    from_port   = 0
    to_port     = 0
    protocol    = "-1"
    cidr_blocks = ["0.0.0.0/0"]
  }
}

resource "aws_instance" "horserun" {
  ami                    = local.ami
  instance_type          = var.instance_type
  key_name               = var.key_name
  subnet_id              = var.subnet_id
  vpc_security_group_ids = [aws_security_group.horserun.id]

  root_block_device {
    volume_size = 40
    volume_type = "gp3"
  }

  tags = merge(var.tags, { Name = "horserun" })
}

resource "aws_ebs_volume" "horserun_data" {
  availability_zone = aws_instance.horserun.availability_zone
  size              = var.data_volume_size_gb
  type              = var.data_volume_type

  tags = merge(var.tags, { Name = "horserun-data" })
}

resource "aws_volume_attachment" "horserun_data" {
  device_name = "/dev/sdf"
  volume_id   = aws_ebs_volume.horserun_data.id
  instance_id = aws_instance.horserun.id
}
