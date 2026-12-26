"""Canlı denemenin yayıncısı: 20 Hz, damgalı."""

import rclpy
from geometry_msgs.msg import PointStamped

rclpy.init()
d = rclpy.create_node("yayinci", namespace="/robotik_deneme")
y = d.create_publisher(PointStamped, "nokta", 10)


def yolla():
    m = PointStamped()
    m.header.stamp = d.get_clock().now().to_msg()
    y.publish(m)


d.create_timer(0.05, yolla)
rclpy.spin(d)
