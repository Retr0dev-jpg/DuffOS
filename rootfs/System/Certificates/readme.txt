Certificates of this computer

A server whose address begins with "https://" shows a certificate that
says who it is, and somebody has signed it. DuffOS knows about 120 of
those who sign for the whole world. A company, a school or a computer at
home may have one of its own, whom nobody else knows.

A certificate in this folder, whose name ends in ".der", says that this
computer trusts whoever it belongs to. If it is one for signing others
("CA:TRUE"), that is true for every server it has signed for, whatever
its name, and for every program that fetches something. So put only one
here that you were given by somebody you know. Taking the file away
takes the trust back.

A certificate is good from one day to another, and those in this folder
are believed no longer than that, whoever they belong to. What fetches
something says so then, with both days. Whoever gave you the certificate
has a new one; put it in the place of the old one. If the day it names
for today is wrong, the clock is (Settings, page Date and time).

The file has to be in the form DER. One that is text and begins with
"-----BEGIN CERTIFICATE-----" is in the other form, PEM. On a computer
with OpenSSL this makes one out of the other:

  openssl x509 -in company.pem -outform der -out company.der

A server that has made its certificate for itself is known by that very
certificate, as long as it is one for a server ("CA:FALSE"). It is then
trusted for that server and for no other one.

Only you and the programs of the system can write here.
