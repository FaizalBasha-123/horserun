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
  iam_instance_profile   = aws_iam_instance_profile.horserun_instance.name

  root_block_device {
    volume_size = 40
    volume_type = "gp3"
  }

  # Format + mount the attached EBS data volume at /opt/horserun so the model
  # cache, Docker-in-Docker data and logs don't fill the 40GB root volume.
  #
  # IMPORTANT (fix): g6.xlarge has BOTH a local NVMe instance store AND multiple
  # EBS volumes (the 40GB root + the 200GB data volume). Raw NVMe names
  # (/dev/nvmeNn1) are NOT stable across reboots, and grep-matching ANY
  # "Amazon_Elastic_Block_Store" serial grabs the first alphabetically (the root
  # volume, which sorts first), NOT the data volume. So we select the EBS device
  # whose SIZE equals the data volume (var.data_volume_size_gb), which uniquely
  # identifies it vs the root volume, and write its stable by-id path to fstab.
  user_data = <<-EOF
    #!/usr/bin/env bash
    set -euo pipefail
    TARGET_SIZE="${var.data_volume_size_gb}"
    # Find the EBS device whose size (in GB) matches the data volume. `lsblk -dn
    # -o NAME,SIZE` reports GiB, so multiply TARGET_SIZE by 1.07 for the GiB
    # label and match a prefix (e.g. 200 -> "200G" / "232.8G" for a 200GiB vol).
    DEV=""
    while IFS= read -r line; do
      name="$(echo "$line" | awk '{print $1}')"
      size="$(echo "$line" | awk '{print $2}')"
      # Match devices whose size rounds to TARGET_SIZE (200G data vs 40G root).
      gbsize="$(echo "$size" | sed 's/G$//' | awk -v t="$TARGET_SIZE" '{s=$1+0; print (s>=t-2 && s<=t+40)?"1":"0"}')"
      if [ "$gbsize" = "1" ] && [ -n "$name" ]; then
        BYID="$(ls /dev/disk/by-id/ | grep "Amazon_Elastic_Block_Store" | while read s; do [ "$(readlink -f /dev/disk/by-id/$s)" = "/dev/$name" ] && echo "$s" && break; done)"
        if [ -n "$BYID" ]; then DEV="/dev/disk/by-id/$BYID"; break; fi
      fi
    done < <(lsblk -dn -o NAME,SIZE)
    if [ -z "$DEV" ]; then
      echo "[horserun] data volume ($${TARGET_SIZE}G) not found; continuing on root volume" >&2
      exit 0
    fi
    # Format only if it has no filesystem yet (never over a device that already
    # holds a filesystem — avoids wiping the root volume).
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
