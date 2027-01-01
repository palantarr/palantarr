# An NNTP server for the live tests (`usenet`): INN, from the archive of
# the pinned base (`images::DEBIAN`, passed as BASE).
ARG BASE
FROM ${BASE}
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends inn2 \
 && rm -rf /var/lib/apt/lists/*
COPY readers.conf /etc/news/readers.conf
# Readers whatever the host's load, and a domain for what it adds to a post.
RUN sed -i 's/^nnrpdloadlimit:.*/nnrpdloadlimit: 0/' /etc/news/inn.conf \
 && echo 'domain: nntp.test' >> /etc/news/inn.conf
EXPOSE 119
USER news
CMD ["/usr/lib/news/bin/innd", "-f"]
