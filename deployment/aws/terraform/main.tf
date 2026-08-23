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

  # Format + mount the attached EBS data volume (aws_volume_attachment below,
  # /dev/sdf -> /dev/nvme1n1 on Nitro) at /opt/horserun so the model cache,
  # Docker-in-Docker data and logs don't fill the 40GB root volume. Runs at
  # first boot, before bootstrap-host.sh populates /opt/horserun.
  user_data = <<-EOF
    #!/usr/bin/env bash
    set -euo pipefail
    # Wait for the EBS device to appear (NVMe name on Nitro, else /dev/sdf).
    DEV=""
    for i in $(seq 1 60); do
      if [ -e /dev/nvme1n1 ]; then DEV=/dev/nvme1n1; break; fi
      if [ -e /dev/sdf ]; then DEV=/dev/sdf; break; fi
      sleep 2
    done
    if [ -z "$DEV" ]; then
      echo "[horserun] data volume not found; continuing on root volume" >&2
      exit 0
    fi
    # Format only if it has no filesystem yet.
    if ! blkid "$DEV" >/dev/null 2>&1; then
      mkfs.ext4 -q "$DEV"
    fi
    mkdir -p /opt/horserun
    if ! grep -qs "/opt/horserun" /etc/fstab; then
      echo "$DEV /opt/horserun ext4 defaults,noatime 0 2" >> /etc/fstab
    fi
    mount -a
    echo "[horserun] data volume $DEV mounted at /opt/horserun"
  EOF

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
